// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Writing at the cursor: the append hot path and the mid-line grid writes.

use alloc::sync::Arc;

use jetfish_line::{Cell, CellWrite};
use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;
use vtty::TermFlags;

use super::midline::{write_mid_line_ascii, write_mid_line_run};
use super::{CellScreen, Flags, coerce_cells, cur_line_at};

impl CellScreen {
    /// Pads a leading gap, then bulk-appends.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    #[inline]
    pub(crate) fn append_ascii_at_cursor(
        &mut self,
        bytes: &[u8],
        width: usize,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> usize {
        let x = self.cursor.x;
        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        if !line.tail_clean_for_ascii() {
            line.truncate_trailing_blanks();
        }
        let styles = &mut state.styles;
        if x < line.len() {
            // For a mid-line overwrite, go straight to the per-char writer.
            return write_mid_line_ascii(
                line,
                &state.text,
                state.offset,
                styles,
                &mut state.scratch,
                x,
                bytes,
                attrs,
                hyperlink,
                state.decsdca > 0,
            );
        }
        line.pad_to(x);
        let written = line.append_ascii_run(
            &mut state.text,
            state.offset,
            styles,
            bytes,
            width as u16,
            attrs,
            hyperlink,
        ) as usize;
        let spilled = line.runs_spilled();
        state
            .scratch
            .set(Flags::NEEDS_FREEZE, state.scratch.contains(Flags::NEEDS_FREEZE) || spilled);
        written
    }

    /// Writes a run at the cursor.
    pub(crate) fn write_at_cursor(
        &mut self,
        text: &str,
        width: usize,
        attrs: Attrs,
        advance_cont: bool,
        widths: Option<&[u8]>,
        dfa: bool,
    ) -> usize {
        let x = self.cursor.x;
        let y = self.cursor.y;
        let state = self.state_mut();
        let line = cur_line_at(&mut state.lines, y);
        let at_end = {
            line.truncate_trailing_blanks();
            x >= line.len()
        };
        if !at_end {
            return self.write_mid_line(text, width, attrs, advance_cont);
        }
        // The append body avoids the second `cur_line_at`.
        let hyperlink = state.pen_hyperlink.clone();
        let protected = state.decsdca > 0;
        let zwj_open = state.scratch.contains(Flags::ZWJ_OPEN);
        let styles = &mut state.styles;
        // The cursor is past the content: a plain mark there materializes a
        // space base.
        let past_content = x > line.len();
        // Protected printing must land in the cell grid so the `protected`
        // bit survives.
        if protected {
            line.coerce_to_cells(&state.text, state.offset);
        }
        line.pad_to(x);
        let text_before = state.text.len();
        let written = line.append_run(
            &mut state.text,
            state.offset,
            styles,
            text,
            width as u16,
            attrs,
            hyperlink,
            protected,
            zwj_open,
            widths,
            dfa,
        ) as usize;
        let text_grew = state.text.len() > text_before;
        let spilled = line.runs_spilled();
        state.scratch.set(Flags::ZWJ_OPEN, text.ends_with('\u{200D}'));
        // A direct mark reopens only when written and a selector or a mark
        // past the content; a plain mark or dropped selector does not.
        state.reopen_after_mark(text, width, text_grew, past_content);
        state
            .scratch
            .set(Flags::NEEDS_FREEZE, state.scratch.contains(Flags::NEEDS_FREEZE) || spilled);
        written
    }

    /// Writes each grapheme mid-line, coerces to the grid once.
    fn write_mid_line(
        &mut self,
        text: &str,
        width: usize,
        attrs: Attrs,
        advance_cont: bool,
    ) -> usize {
        let x = self.cursor.x;
        let hyperlink = self.pen_hyperlink.clone();
        let insert = self.buf.flags.contains(TermFlags::INSERT);
        let cols = self.shared.grid.x;
        let protected = self.decsdca > 0;
        // For zero-width attachment, with a pending wrap the cursor is on the
        // rightmost char, else the mark attaches to the cell before it.
        // `grapheme_open` takes the left cell only when unpinned.
        let prefer_before = self.grapheme_open() && !self.scratch.contains(Flags::WRAP_PENDING);
        let zwj_open = self.zwj_open();
        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        let styles = &mut state.styles;
        if protected {
            line.coerce_to_cells(&state.text, state.offset);
        }
        if insert {
            // `IRM`, `CSI 4h` inserts `width` blank cells at the cursor,
            // shifting the tail right, before writing the run.
            let cells = line.coerce_cells(&state.text, state.offset);
            for _ in 0..width {
                cells.insert(x, Cell::null());
            }
            cells.truncate(cols);
        }
        // A pure-ASCII overwrite has every byte one cell.
        if text.is_ascii() {
            let mut col = x;
            for &b in text.as_bytes() {
                line.set_cell(
                    &mut state.text,
                    state.offset,
                    styles,
                    CellWrite {
                        x: col,
                        ch: b as char,
                        combining: None,
                        width: 1,
                        attrs,
                        hyperlink: hyperlink.clone(),
                        protected,
                        prefer_before,
                    },
                );
                col += 1;
            }
            // ASCII never ends with an open ZWJ.
            state.scratch.set(Flags::ZWJ_OPEN, false);
            return col - x;
        }
        {
            write_mid_line_run(
                line,
                &mut state.text,
                state.offset,
                styles,
                &mut state.scratch,
                x,
                text,
                attrs,
                hyperlink,
                protected,
                prefer_before,
                zwj_open,
                advance_cont,
            )
        }
    }

    /// Returns `true` if a direct VS16 on the rightmost column must be
    /// dropped.
    pub(crate) fn vs16_drops_at_rightmost(&mut self) -> bool {
        if self.buf.flags.contains(TermFlags::WRAPAROUND) {
            return false;
        }
        let x = self.cursor.x;
        if x != self.last_col() {
            return false;
        }
        let state = self.state_mut();
        let y = state.cursor.y;
        let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
        cells.get(x).is_some_and(|c| vs16_widenable(*c))
    }

    /// Rewraps a VS16 on a base at the rightmost column.
    pub(crate) fn rewrap_vs16_base(&mut self) -> bool {
        let x = self.cursor.x;
        if x != self.last_col() {
            return false;
        }
        let (base_ch, base_attrs) = {
            let state = self.state_mut();
            let y = state.cursor.y;
            let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
            let Some(cell) = cells.get(x) else {
                return false;
            };
            if !vs16_widenable(*cell) {
                return false;
            }
            (cell.ch(), cell.attrs(&state.styles))
        };
        // Remove the base from the rightmost cell, wrap, re-write it on the
        // new line.
        self.erase_line_range(x, x + 1, false, false);
        self.wrap_newline();
        let mut buf = [0_u8; 4];
        let encoded = base_ch.encode_utf8(&mut buf);
        self.write_at_cursor(encoded, 1, base_attrs, false, None, true);
        // `write_at_cursor` does not advance the cursor; park it past the
        // re-written base so the VS16 write attaches to the base, col 0 and
        // the widening advances to col 2.
        self.cursor.x = 1;
        true
    }

    /// Writes the fitting prefix of an overflowing run, up to `avail` cells
    /// and return the bytes written. ASCII splits on bytes, one cell each;
    /// a non-ASCII run measures the prefix by display width.
    pub(super) fn write_overflow_prefix(
        &mut self,
        rest: &str,
        rest_width: usize,
        avail: usize,
        attrs: Attrs,
    ) -> usize {
        let bytes = if rest.len() == rest_width {
            avail.min(rest.len())
        } else {
            let widths = vtty_width::cell_widths(rest);
            vtty_width::TextWidths::new(rest, &widths).prefix_fitting(avail).0
        };
        if bytes > 0 {
            self.write_at_cursor(&rest[..bytes], avail.min(rest_width), attrs, false, None, true);
        }
        bytes
    }
}

/// Returns `true` if a VS16 would widen `cell`.
#[inline]
const fn vs16_widenable(c: Cell) -> bool {
    c.width() == 1 && vtty_width::is_vs_target(c.ch())
}
