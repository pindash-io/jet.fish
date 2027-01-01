// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Appending, padding and cell mutation.

use super::*;

/// A single cell write.
#[derive(Debug)]
pub struct CellWrite {
    /// The target column.
    pub x: usize,
    /// The written char.
    pub ch: char,
    /// The combining marks to append.
    pub combining: Option<Arc<CompactString>>,
    /// The display width in cells.
    pub width: u8,
    /// The `SGR` attributes.
    pub attrs: Attrs,
    /// The `OSC 8` hyperlink.
    pub hyperlink: Option<Arc<Hyperlink>>,
    /// The `DECSCA` protected-cell flag.
    pub protected: bool,
    /// The prefer-before flag.
    pub prefer_before: bool,
}

impl Line {
    /// Returns the hyperlink at cell column `col`, 0-based, if any.
    #[must_use]
    pub fn hyperlink_at(&self, col: usize) -> Option<Arc<Hyperlink>> {
        match self {
            Self::Cells(m) => {
                let extras = m.extras_slice();
                let mut c = 0;
                for cell in &m.cells {
                    let end = c + cell.width() as usize;
                    if col < end {
                        return cell.extra_ref(extras).and_then(|e| e.hyperlink.clone());
                    }
                    c = end;
                }
                None
            }
            Self::Clustered(cl) => {
                // The leading gap has no hyperlink; the runs share one per run.
                if col < cl.start_col as usize {
                    return None;
                }
                let mut c = cl.start_col as usize;
                for run in &cl.runs {
                    let end = c + run.cell_width as usize;
                    if col < end {
                        return run.hyperlink(&cl.extras).cloned();
                    }
                    c = end;
                }
                None
            }
        }
    }

    /// Appends `n` blank cells.
    #[inline]
    pub fn append_blanks(&mut self, n: usize) {
        match self {
            Self::Clustered(cl) => cl.append_blanks(n),
            Self::Cells(cells) => {
                cells.extend(core::iter::repeat_n(Cell::null(), n));
            }
        }
    }

    /// Grows to `target` cells with gap blanks.
    pub fn pad_to(&mut self, target: usize) {
        let len = self.len();
        if target > len {
            self.append_blanks(target - len);
        }
    }

    /// Grows to `target` cells with materialized blanks.
    pub fn pad_materialized_to(&mut self, target: usize) {
        let len = self.len();
        if target > len {
            match self {
                Self::Clustered(cl) => {
                    cl.append_materialized_blanks(target - len);
                }
                Self::Cells(cells) => {
                    cells.extend(core::iter::repeat_n(Cell::null(), target - len));
                }
            }
        }
    }

    /// Appends a pure-ASCII run. The grid shape falls back
    /// to [`Self::append_run`].
    ///
    /// # Panics
    ///
    /// Panics in debug builds if `text` is not ASCII.
    #[inline]
    pub fn append_ascii_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        text: &[u8],
        width: u16,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        match self {
            Self::Clustered(cl) => {
                let style = styles.intern(attrs);
                cl.append_ascii_run(arena, offset, text, width, style, hyperlink)
            }
            Self::Cells(_) => {
                let text = core::str::from_utf8(text).expect("ASCII run is UTF-8");
                self.append_run(
                    arena, offset, styles, text, width, attrs, hyperlink, false, false, None, false,
                )
            }
        }
    }

    /// Appends a standalone width-2 run, CJK/kana/fullwidth/emoji-presentation, no
    /// ZWJ/VS/combining. The grid shape falls back to [`Self::append_run`].
    #[inline]
    pub fn append_wide_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        text: &str,
        width: u16,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        match self {
            Self::Clustered(cl) => {
                let style = styles.intern(attrs);
                cl.append_wide_run(arena, offset, text, width, style, hyperlink)
            }
            Self::Cells(_) => self.append_run(
                arena, offset, styles, text, width, attrs, hyperlink, false, false, None, false,
            ),
        }
    }

    /// Appends one styled run of text.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn append_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        text: &str,
        width: u16,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
        protected: bool,
        zwj_open: bool,
        widths: Option<&[u8]>,
        dfa: bool,
    ) -> u16 {
        match self {
            Self::Clustered(cl) => {
                let style = styles.intern(attrs);
                cl.append_run(arena, offset, text, width, style, hyperlink, widths, zwj_open, dfa)
            }
            Self::Cells(cells) => {
                // A zero-width mark attaches to a base glyph, or drops.
                let ch_width =
                    text.chars().next().map_or(0, |c| vtty_width::cell_width(c).unwrap_or(0));
                if width == 0 || ch_width == 0 {
                    return attach_zero_width_mark(
                        cells, styles, text, attrs, protected, hyperlink,
                    );
                }
                // Sequence-aware widths; a per-char max(1) would split a ZWJ.
                let widths = vtty_width::cell_widths(text);
                let mut chars = text.chars().zip(widths.iter()).peekable();
                // An open ZWJ makes the first char a 0-cell continuation (GB9).
                let skip_lead = if zwj_open {
                    cells.open_zwj_lead(&[cells.len().saturating_sub(1)])
                } else {
                    None
                };
                let mut skip_first = skip_lead.is_some()
                    && text.chars().next().is_some_and(vtty_width::is_zwj_target);
                // The merge drops the first char's cells, so the reported advance
                // shrinks by the same amount.
                let mut written = width;
                while let Some((c, &w0)) = chars.next() {
                    let w = w0.max(1) as u8;
                    let mut combining = CompactString::default();
                    collect_combining(&mut chars, &mut combining);
                    if skip_first {
                        // A 0-cell continuation appends to the base, count unchanged.
                        skip_first = false;
                        written = written.saturating_sub(w as u16);
                        if let Some(lead) = skip_lead {
                            cells.merge_zwj_cont(lead, c, &mut combining);
                        }
                        continue;
                    }
                    let combining =
                        if combining.is_empty() { None } else { Some(Arc::new(combining)) };
                    cells.push_glyph(
                        styles,
                        GlyphSpec {
                            attrs,
                            ch: c,
                            width: w,
                            protected,
                            hyperlink: hyperlink.clone(),
                            combining,
                        },
                    );
                    if w > 1 {
                        cells.push(Cell::pad(0, protected));
                    }
                }
                written
            }
        }
    }
}

impl Line {
    /// Switches to the cell grid.
    pub fn coerce_to_cells(&mut self, arena: &[u8], offset: usize) {
        if let Self::Clustered(cl) = self {
            let m = cl.to_cells(arena, offset);
            *self = Self::Cells(m);
        }
    }

    /// Returns the materialized grid, coercing this line first if it
    /// is still clustered.
    pub fn coerce_cells(&mut self, arena: &[u8], offset: usize) -> &mut Materialized {
        self.coerce_to_cells(arena, offset);
        match self {
            Self::Cells(cells) => cells,
            Self::Clustered(_) => {
                unreachable!("coerce_to_cells materializes")
            }
        }
    }

    /// Writes one cell at `x`, coercing for a mid-line write. `mark_before` reports
    /// a width-0 mark attached left of the cursor.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn set_cell(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        write: CellWrite,
    ) -> (u8, bool) {
        let CellWrite { x, ch, combining, width, attrs, hyperlink, protected, prefer_before } =
            write;
        if let Self::Clustered(cl) = self {
            // Pad implied blanks up to `x`, then append if we're still at
            // the end: the append hot path stays clustered.
            let pad = (x as u32).saturating_sub(cl.len);
            if pad > 0 {
                cl.append_blanks(pad as usize);
            }
            if cl.len == x as u32 {
                let style = styles.intern(attrs);
                // Append the base and its combining mark together: a drop
                // here would turn a Khmer coeng/vowel sign into a full cell.
                let mut text = CompactString::default();
                text.push(ch);
                if let Some(cm) = &combining {
                    text.push_str(cm);
                }
                let w = cl.append_run(
                    arena,
                    offset,
                    &text,
                    width as u16,
                    style,
                    hyperlink,
                    None,
                    false,
                    true,
                );
                // `written`: 2 = a standalone cell, 1 = attached, 0 = dropped.
                return (if w > 0 { 2 } else { 1 }, false);
            }
            // Mid-line edit: switch to the editable shape once.
            let m = cl.to_cells(arena, offset);
            *self = Self::Cells(m);
        }
        if let Self::Cells(cells) = self {
            // A zero-width mark attaches to the base at/before the cursor.
            if vtty_width::cell_width(ch) == Some(0) {
                return cells.set_mark_cell(
                    x,
                    ch,
                    &combining,
                    attrs,
                    &hyperlink,
                    protected,
                    prefer_before,
                    styles,
                );
            }
            // Overwriting a cell clears any orphaned continuation too.
            clear_wide_cells(cells, x, Cell::null());
            if width > 1 {
                clear_wide_cells(cells, x + 1, Cell::null());
            }
            cells.extend_nulls(x + 1);
            cells.set_glyph(
                styles,
                x,
                GlyphSpec { attrs, ch, width, protected, hyperlink: hyperlink.clone(), combining },
            );
            if width > 1 {
                cells.extend_nulls(x + 2);
                cells[x + 1] = Cell::pad(0, protected);
            }
            return (1, false);
        }
        (0, false)
    }

    /// Overwrites one cell with a plain ASCII char. The caller guarantees
    /// `x < len()`.
    pub fn set_ascii_cell(
        &mut self,
        arena: &[u8],
        offset: usize,
        styles: &mut StyleSet,
        x: usize,
        ch: u8,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
        protected: bool,
    ) {
        if let Self::Clustered(cl) = self {
            let m = cl.to_cells(arena, offset);
            *self = Self::Cells(m);
        }
        let Self::Cells(cells) = self else {
            unreachable!("coerced to Cells above");
        };
        clear_wide_cells(cells, x, Cell::null());
        cells.extend_nulls(x + 1);
        if hyperlink.is_none() {
            cells[x] =
                Cell::glyph_with_extra(ch as char, styles.intern(attrs), 1, protected, NO_EXTRA);
        } else {
            cells.set_glyph(
                styles,
                x,
                GlyphSpec {
                    attrs,
                    ch: ch as char,
                    width: 1,
                    protected,
                    hyperlink,
                    combining: None,
                },
            );
        }
    }

    /// Overwrites a run of ASCII cells with one style, clearing wide partners
    /// only at the two run boundaries.
    pub fn set_ascii_cells(
        &mut self,
        arena: &[u8],
        offset: usize,
        styles: &mut StyleSet,
        x: usize,
        bytes: &[u8],
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
        protected: bool,
    ) -> usize {
        let cells = self.coerce_cells(arena, offset);
        let n = bytes.len();
        let end = x + n;
        // Clear the wide partner at each boundary; interior wide pairs are
        // overwritten together.
        clear_wide_cells(cells, x, Cell::null());
        if cells.get(end - 1).is_some_and(|c| c.width() > 1) && end < cells.len() {
            cells[end] = Cell::null();
        }
        cells.extend_nulls(end);
        let sid = styles.intern(attrs);
        let extra_idx = cells.alloc_extra(hyperlink, None);
        for (cell, &b) in cells[x..end].iter_mut().zip(bytes) {
            *cell = Cell::glyph_with_extra(b as char, sid, 1, protected, extra_idx);
        }
        n
    }
}

/// Attaches a zero-width mark to the preceding base, or writes it standalone.
/// Returns the advance.
#[inline]
fn attach_zero_width_mark(
    cells: &mut Materialized,
    styles: &mut StyleSet,
    text: &str,
    attrs: Attrs,
    protected: bool,
    hyperlink: Option<Arc<Hyperlink>>,
) -> u16 {
    // A lone zero-width mark, print's `write_at_cursor, mark, 0`, attaches to
    // the last base cell, not a fresh 1-cell mark.
    let n = cells.len();
    let lead = cont_lead(cells, n.saturating_sub(1));
    let selector = vtty_width::Selector::from_char(text.chars().next().unwrap_or('\0'));
    if cells.get(lead).is_some_and(|c| is_mark_base(*c, selector)) {
        // A ZWJ/VS after a non-emoji base is a stray, the DFA rejects it:
        // drop.
        if text
            .chars()
            .next()
            .is_some_and(|c| !vtty_width::Selector::from_char(c).is_attachable_to(cells[lead].ch()))
        {
            return 0;
        }
        // The first selector locks the width; VS16/VS15 widen or narrow, a
        // second plain mark promotes, and a plain mark appends.
        return match cells.attach_mark(lead, selector, text, protected, attrs, styles) {
            MarkAttach::Appended => 0,
            MarkAttach::Promoted => 1,
        };
    }
    // No base cell: a lone plain mark on an empty line is a standalone 1-cell
    // glyph; a lone selector stays invisible.
    if cells.is_empty() && selector.is_none() && !cells.blank {
        let mut chars = text.chars();
        let Some(first) = chars.next() else { return 0 };
        let rest: String = chars.collect();
        let combining =
            if rest.is_empty() { None } else { Some(Arc::new(CompactString::from(rest))) };
        cells.push_glyph(
            styles,
            GlyphSpec { attrs, ch: first, width: 1, protected, hyperlink, combining },
        );
        return 1;
    }
    0
}
