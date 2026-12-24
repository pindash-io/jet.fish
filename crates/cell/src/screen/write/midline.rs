// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Mid-line write path.
//!
//! The in-place `CellState` write and the mid-line run writers.

use alloc::sync::Arc;
use alloc::vec::Vec;

use compact_str::CompactString;
use jetfish_line::{CellWrite, Line, StyleSet};
use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;

use super::{CellState, Flags, cur_line_at};
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
use super::erase_sixel_overlap;

impl CellState {
    /// Advances the cursor after an in-place ASCII write.
    #[inline]
    pub(crate) fn advance_ascii_fast(
        &mut self,
        written: usize,
        right_limit: usize,
        _cell: Option<glam::Vec2>,
        _start_x: usize,
        _y: usize,
    ) {
        self.cursor.x += written;
        let wrap = self.cursor.x >= right_limit;
        self.scratch.set(Flags::WRAP_PENDING, wrap);
        if wrap {
            self.cursor.x = right_limit - 1;
        }
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        if let Some(cell) = _cell {
            erase_sixel_overlap(&mut self.buf, cell, _start_x, _y, written);
        }
    }

    /// Writes an ASCII run over the cells at the cursor, a true mid-line edit, and
    /// advance.
    #[inline]
    pub(crate) fn put_ascii_midline_fast(
        &mut self,
        x: usize,
        y: usize,
        bytes: &[u8],
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
        protected: bool,
        right_limit: usize,
        cell: Option<glam::Vec2>,
    ) {
        let line = cur_line_at(&mut self.lines, y);
        let written = write_mid_line_ascii(
            line,
            &self.text,
            self.offset,
            &mut self.styles,
            &mut self.scratch,
            x,
            bytes,
            attrs,
            hyperlink,
            protected,
        );
        self.advance_ascii_fast(written, right_limit, cell, x, y);
    }

    /// Reopens the grapheme after a width-0 mark.
    pub(crate) fn reopen_after_mark(
        &mut self,
        text: &str,
        width: usize,
        text_grew: bool,
        past_content: bool,
    ) {
        if width != 0 {
            return;
        }
        let first = text.chars().next().unwrap_or(' ');
        let is_sel = !vtty_width::Selector::from_char(first).is_none();
        let is_zwj = first == '\u{200D}';
        if (text_grew && (is_sel || past_content)) || (!text_grew && is_zwj) {
            self.scratch.set(Flags::GRAPHEME_OPEN, true);
        }
    }
}

/// Writes a mid-line non-ASCII run.
pub(crate) fn write_mid_line_run(
    line: &mut Line,
    arena: &mut Vec<u8>,
    offset: usize,
    styles: &mut StyleSet,
    scratch: &mut Flags,
    x: usize,
    run: &str,
    attrs: Attrs,
    hyperlink: Option<Arc<Hyperlink>>,
    protected: bool,
    prefer_before: bool,
    zwj_open: bool,
    advance_cont: bool,
) -> usize {
    let widths = vtty_width::cell_widths(run);
    let mut col = x;
    let mut iter = run.chars().zip(widths.iter()).peekable();
    // An open trailing ZWJ makes the run's first char a 0-cell continuation:
    // merge it into the base.
    let skip_lead = if zwj_open {
        let cells = line.coerce_cells(arena, offset);
        cells.open_zwj_lead(&[x, x.saturating_sub(1)])
    } else {
        None
    };
    let mut skip_first =
        skip_lead.is_some() && run.chars().next().is_some_and(vtty_width::is_zwj_target);
    let mut dropped_zwj = false;
    while let Some((c, &w0)) = iter.next() {
        let w = w0.max(1) as u8;
        // Group the following zero-width marks, combining / VS16 / ZWJ-sequence
        // continuations, into this cell.
        let mut combining = CompactString::default();
        jetfish_line::collect_combining(&mut iter, &mut combining);
        if skip_first {
            // A 0-cell continuation appends to the base's combining; on the
            // base's continuation advance to the grapheme end, at the base
            // overwrite.
            skip_first = false;
            if let Some(lead) = skip_lead {
                let cells = line.coerce_cells(arena, offset);
                cells.merge_zwj_cont(lead, c, &mut combining);
                if advance_cont && x > lead {
                    col = lead + cells[lead].width() as usize;
                }
            }
            continue;
        }
        let cm = if combining.is_empty() { None } else { Some(Arc::new(combining)) };
        let (written, mark_before) = line.set_cell(
            arena,
            offset,
            styles,
            CellWrite {
                x: col,
                ch: c,
                combining: cm,
                width: w,
                attrs,
                hyperlink: hyperlink.clone(),
                protected,
                prefer_before,
            },
        );
        // A plain combining mark does not reopen the grapheme; only a selector
        // or an append-path gap mark does.
        if w0 == 0 && !vtty_width::Selector::from_char(c).is_none() && written != 0 && mark_before {
            scratch.set(Flags::GRAPHEME_OPEN, true);
        }
        if written == 0 && c == '\u{200D}' {
            // A dropped stray ZWJ must not open the joiner.
            dropped_zwj = true;
        }
        // A 0-width char always attaches to a base, so its lone width must not
        // advance the cursor.
        col += if vtty_width::cell_width(c) == Some(0) {
            if written == 2 { 1 } else { 0 }
        } else {
            w as usize
        };
    }
    scratch.set(Flags::ZWJ_OPEN, run.ends_with('\u{200D}') && !dropped_zwj);
    col.saturating_sub(x)
}

/// Writes a mid-line ASCII run, every byte one cell.
#[inline]
pub(crate) fn write_mid_line_ascii(
    line: &mut Line,
    text: &[u8],
    offset: usize,
    styles: &mut StyleSet,
    scratch: &mut Flags,
    x: usize,
    bytes: &[u8],
    attrs: Attrs,
    hyperlink: Option<Arc<Hyperlink>>,
    protected: bool,
) -> usize {
    if protected {
        line.coerce_to_cells(text, offset);
    }
    let mut col = x;
    for &b in bytes {
        line.set_ascii_cell(text, offset, styles, col, b, attrs, hyperlink.clone(), protected);
        col += 1;
    }
    scratch.set(Flags::ZWJ_OPEN, false);
    col - x
}
