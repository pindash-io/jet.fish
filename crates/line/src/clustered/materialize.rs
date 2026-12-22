// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The clustered line materialization, run text back into cells.

use alloc::sync::Arc;
use alloc::vec::Vec;

use compact_str::CompactString;
use jetfish_protocol::Hyperlink;

use super::super::Materialized;
use super::super::cell::{Cell, NO_EXTRA as CELL_NO_EXTRA};
use super::ClusteredLine;

impl ClusteredLine {
    /// Emits one run's cells from its per-char `(char, width)` pairs, grouping
    /// the 0-width marks into the base and resolving the per-char mark styles.
    fn emit_run(
        m: &mut Materialized,
        base_sid: u16,
        cell_width: u16,
        hyperlink: Option<&Arc<Hyperlink>>,
        chars: impl Iterator<Item = (char, u8)>,
        styles: Option<&[u16]>,
    ) {
        // `enumerate` is the index into `styles`, parallel to the chars; the
        // marks grouped below advance it for free.
        let mut chars = chars.enumerate().peekable();
        let mut emitted = 0_usize;
        while emitted < cell_width as usize {
            let Some((idx, (c, w0))) = chars.next() else { break };
            let sid = styles.and_then(|s| s.get(idx).copied()).unwrap_or(base_sid);
            let w = (w0 as usize).max(1).min(cell_width as usize - emitted) as u8;
            let mut combining = CompactString::default();
            // `next_if` consumes only the marks, leaving the next base in place.
            while let Some((_, (mark, _))) = chars.next_if(|(_, (_, nw))| *nw == 0) {
                combining.push(mark);
            }
            let combining = if combining.is_empty() { None } else { Some(Arc::new(combining)) };
            let extra_idx = m.alloc_extra(hyperlink.cloned(), combining);
            m.cells.push(Cell::glyph_with_extra(c, sid, w, false, extra_idx));
            emitted += w as usize;
        }
    }

    /// Reconstructs the visible cells.
    ///
    /// One walk over `runs` and `text` that the other
    /// read paths derive from.
    #[must_use]
    pub fn visible_cells(&self, arena: &[u8], offset: usize) -> Materialized {
        let mut m = Materialized::new(Vec::with_capacity(self.len as usize));
        self.fill_visible_cells(arena, offset, &mut m);
        m
    }

    /// Writes [`Self::visible_cells`] into the caller's scratch buffers,
    /// for the grep pane's per-line-per-frame call.
    pub fn visible_cells_into(&self, arena: &[u8], offset: usize, out: &mut Materialized) {
        out.cells.clear();
        out.extras = None;
        out.wrapped = false;
        out.dead_len = 0;
        out.blank = false;
        out.cells.reserve(self.len as usize);
        self.fill_visible_cells(arena, offset, out);
    }

    /// Fills `m`'s cells from the runs and text, the shared walk behind
    /// [`Self::visible_cells`] and [`Self::visible_cells_into`]. `m` must be
    /// empty: no cells, no extras, cleared flags.
    fn fill_visible_cells(&self, arena: &[u8], offset: usize, m: &mut Materialized) {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent("visible_cells");

        // Leading gap: `start_col` blank cells, the implicit column pad.
        m.cells.extend(core::iter::repeat_n(Cell::null(), self.start_col as usize));
        let text = self.as_str(arena, offset);
        let mut byte = 0_usize;
        for run in &self.runs {
            if run.blank {
                let sid = run.style;
                m.cells
                    .extend(core::iter::repeat_n(Cell::pad(sid, false), run.cell_width as usize));
                continue;
            }
            let slice = &text[byte..byte + run.text_len as usize];
            // Pure-ASCII run: every byte is one 1-cell char.
            if !run.non_ascii {
                let extra_idx = match run.hyperlink(&self.extras) {
                    None => CELL_NO_EXTRA,
                    Some(h) => m.alloc_extra(Some(h.clone()), None),
                };
                let sid = run.style;
                m.cells.extend(
                    slice
                        .bytes()
                        .map(|b| Cell::glyph_with_extra(b as char, sid, 1, false, extra_idx)),
                );
                byte += run.text_len as usize;
                continue;
            }
            // Non-ASCII run: the stored record, or a re-derive when the
            // write path skipped the store.
            if !run.has_widths(&self.extras) {
                if !run.dfa {
                    Self::emit_run(
                        m,
                        run.style,
                        run.cell_width,
                        run.hyperlink(&self.extras),
                        slice.chars().map(|c| (c, vtty_width::cell_width(c).unwrap_or(0) as u8)),
                        None,
                    );
                } else {
                    // `zip` consumes the width vec lazily; no `u8` copy.
                    let ws = vtty_width::cell_widths(slice);
                    Self::emit_run(
                        m,
                        run.style,
                        run.cell_width,
                        run.hyperlink(&self.extras),
                        slice.chars().zip(ws).map(|(c, w)| (c, w as u8)),
                        None,
                    );
                }
                byte += run.text_len as usize;
                continue;
            }
            Self::emit_run(
                m,
                run.style,
                run.cell_width,
                run.hyperlink(&self.extras),
                slice.chars().zip(run.widths(&self.extras).iter().copied()),
                Some(run.styles(&self.extras)),
            );
            byte += run.text_len as usize;
        }
        // Same stripped-row rule as `visible_cells`.
        if self.runs.is_empty() {
            m.cells.resize(self.len as usize, Cell::null());
        }
    }

    /// Materializes into a cell grid.
    ///
    /// One-time switch to the editable shape. Wide chars re-add
    /// their blank continuation.
    #[must_use]
    pub fn to_cells(&self, arena: &[u8], offset: usize) -> Materialized {
        let mut m = self.visible_cells(arena, offset);
        m.dead_len = self.range_len() as u32;
        m.blank = self.blank;
        m = m.with_wide_trailers();
        // Preserve the full cell count: the visible walk elides a trailing gap that
        // `len` counts, so a coercing edit must not shrink the line, the 94 B.
        m.cells.resize(self.len as usize, Cell::null());
        m
    }
}
