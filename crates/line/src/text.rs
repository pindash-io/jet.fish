// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Hashing, text extraction and materialization.

use super::*;

impl Line {
    /// Returns the cheap hash of the text, attributes, and hyperlinks for
    /// viewport-diff caching.
    #[must_use]
    pub fn content_hash(&self, arena: &[u8], offset: usize, styles: &[Attrs]) -> u64 {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent("content_hash");
        use core::hash::{Hash, Hasher};
        let mut h = new_hasher();
        match self {
            Self::Clustered(cl) => {
                cl.as_str(arena, offset).hash(&mut h);
                // The leading gap is content, it shifts every cell's column,
                // so it must invalidate the layout cache too.
                cl.start_col.hash(&mut h);
                for c in &cl.runs {
                    c.hash_into(&mut h, styles, &cl.extras);
                }
            }
            Self::Cells(cells) => {
                let extras = cells.extras_slice();
                for c in cells {
                    c.hash_into(&mut h, styles, extras);
                }
            }
        }
        h.finish()
    }

    /// Returns the archive text, trailing blanks trimmed.
    ///
    /// Borrowed for a clustered line without a leading gap, and owned otherwise.
    #[must_use]
    pub fn trimmed_str<'a>(&self, arena: &'a [u8], offset: usize) -> alloc::borrow::Cow<'a, str> {
        match self {
            Self::Clustered(cl) => {
                let text = cl.as_str(arena, offset).trim_end();
                if text.is_empty() || cl.start_col == 0 {
                    alloc::borrow::Cow::Borrowed(text)
                } else {
                    // The leading gap is the raw-`LF` column pad: emit it as spaces so
                    // the archived line keeps its column, as `text()` does.
                    let mut s = String::with_capacity(cl.start_col as usize + text.len());
                    s.extend(core::iter::repeat_n(' ', cl.start_col as usize));
                    s.push_str(text);
                    alloc::borrow::Cow::Owned(s)
                }
            }
            Self::Cells(_) => {
                let mut s = self.text(arena, offset);
                let end = s.trim_end().len();
                s.truncate(end);
                alloc::borrow::Cow::Owned(s)
            }
        }
    }

    /// Returns the line's text with gap runs as spaces.
    #[must_use]
    pub fn text(&self, arena: &[u8], offset: usize) -> String {
        match self {
            Self::Clustered(cl) => {
                // The arena already holds the line's text with marks inline; only the gap
                // runs, the leading `start_col` and mid-line blank runs, are implicit.
                // Expand them directly instead of the `visible_cells` materialization round-
                // trip.
                let text = cl.as_str(arena, offset);
                let mut s = String::with_capacity(self.len());
                s.extend(core::iter::repeat_n(' ', cl.start_col as usize));
                let mut byte = 0_usize;
                for run in &cl.runs {
                    if run.blank {
                        s.extend(core::iter::repeat_n(' ', run.cell_width as usize));
                        continue;
                    }
                    s.push_str(&text[byte..byte + run.text_len as usize]);
                    byte += run.text_len as usize;
                }
                // An all-blank line carries its width in `len` with no runs,
                // the `visible_cells` resize fallback: materialize the
                // implicit trailing blanks.
                if cl.runs.is_empty() {
                    s.extend(core::iter::repeat_n(' ', self.len() - s.len()));
                }
                s
            }
            Self::Cells(m) => {
                // Walk the grid directly, skipping wide continuations, instead of
                // the `visible_cells` clone round-trip.
                let extras = m.extras_slice();
                let mut s = String::with_capacity(self.len());
                let mut skip = 0;
                for cell in &m.cells {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    s.push(cell.ch());
                    if let Some(cm) = cell.combining(extras) {
                        s.push_str(cm);
                    }
                    if cell.width() > 1 {
                        skip = cell.width() as usize - 1;
                    }
                }
                s
            }
        }
    }
}

impl Line {
    /// Returns the visible cells.
    ///
    /// Wide chars appear once with `width == 2`; gaps expand to blanks.
    #[must_use]
    pub fn visible_cells(&self, arena: &[u8], offset: usize) -> Materialized {
        match self {
            Self::Clustered(cl) => cl.visible_cells(arena, offset),
            Self::Cells(m) => {
                // Skip the blank wide-continuation cells;
                // the extras table is shared by `extra_idx` and stays whole.
                let mut cells = Vec::with_capacity(m.cells.len());
                push_visible_cells(m, &mut cells);
                Materialized {
                    cells,
                    extras: m.extras.clone(),
                    wrapped: false,
                    dead_len: 0,
                    blank: false,
                }
            }
        }
    }

    /// Returns the rendered width of the cell at `col`.
    #[must_use]
    pub fn cell_width_at(&self, arena: &[u8], offset: usize, col: usize) -> Option<u8> {
        match self {
            Self::Cells(m) => width_at(&m.cells, col),
            // Clustered lines fall back to materialization; the cursor line
            // is normally already cell-grid materialized.
            Self::Clustered(cl) => width_at(&cl.visible_cells(arena, offset).cells, col),
        }
    }

    /// Writes [`Self::visible_cells`] into the caller's scratch buffers.
    pub fn visible_cells_into(&self, arena: &[u8], offset: usize, out: &mut Materialized) {
        match self {
            Self::Clustered(cl) => cl.visible_cells_into(arena, offset, out),
            Self::Cells(m) => {
                // Skip the blank wide-continuation cells;
                // the extras table is shared by `extra_idx` and stays whole.
                out.cells.clear();
                out.wrapped = false;
                out.dead_len = 0;
                out.blank = false;
                match (&m.extras, out.extras.as_mut()) {
                    (None, _) => out.extras = None,
                    (Some(src), Some(dst)) => {
                        dst.clear();
                        dst.extend(src.iter().cloned());
                    }
                    (Some(src), None) => out.extras = Some(src.clone()),
                }
                out.cells.reserve(m.cells.len());
                push_visible_cells(m, &mut out.cells);
            }
        }
    }
}

/// Appends `m`'s cells to `cells`, eliding the blank wide-continuation cells.
fn push_visible_cells(m: &Materialized, cells: &mut Vec<Cell>) {
    let mut skip = 0_usize;
    for cell in &m.cells {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        cells.push(*cell);
        if cell.width() > 1 {
            skip = cell.width() as usize - 1;
        }
    }
}

/// Returns the width of the cell spanning column `col`, or `None` past the end.
fn width_at(cells: &[Cell], mut col: usize) -> Option<u8> {
    for cell in cells {
        let w = cell.width() as usize;
        if col < w {
            return Some(cell.width());
        }
        col = col.saturating_sub(w);
    }
    None
}
