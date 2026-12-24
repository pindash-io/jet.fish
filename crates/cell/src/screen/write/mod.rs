// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Streaming write path.
//!
//! Converts printable text to cell runs, the `cat` hot path. Stays clustered
//! until a mid-line edit forces materialization.

#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
use alloc::vec::Vec;

use jetfish_line::Line;
use vtty::TermFlags;

use super::{CellScreen, CellState, Flags, coerce_cells, cur_line_at};

mod cursor;
mod flush;
mod midline;
mod run;

impl CellScreen {
    #[inline]
    pub(crate) fn cur_line(&mut self) -> &mut Line {
        // Aggressive cursor movement, nvim's startup can leave `cursor.y`
        // past the last line; pad on access instead of panicking. The hot
        // path checks the length once and indexes directly.
        let y = self.cursor.y;
        if y < self.lines.len() {
            return &mut self.lines[y];
        }
        while self.lines.len() <= y {
            self.lines.push_back(Line::new());
        }
        &mut self.lines[y]
    }

    /// Returns the exclusive wrap column.
    #[inline]
    fn right_limit(&self, col: usize) -> usize {
        if col <= self.buf.margin.y { self.buf.margin.y + 1 } else { self.shared.grid.x }
    }

    /// Returns `true` if autowrap is active at `row`.
    #[inline]
    pub(crate) fn autowrap_at(&self, row: usize) -> bool {
        self.buf.flags.contains(TermFlags::WRAPAROUND)
            && (self.scratch.contains(Flags::INPUT_STARTED)
                || self.prompt_start_row.is_none_or(|p| row != p && row != p.saturating_add(1)))
    }

    /// Advances the cursor `written` cells and applies the right-margin rule.
    #[inline]
    fn advance_cursor(&mut self, written: usize, right_limit: usize) {
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        let start_x = self.cursor.x;
        let row = self.cursor.y;
        self.cursor.x += written;
        if self.autowrap_at(row) {
            let wrap = self.cursor.x >= right_limit;
            self.scratch.set(Flags::WRAP_PENDING, wrap);
            if wrap {
                // The cursor does not leave the right margin; the pending-
                // wrap flag alone triggers the next wrap.
                self.cursor.x = right_limit - 1;
            }
        } else {
            // After a `DECAWM` reset, or on the prompt's first line, the
            // cursor never leaves the right margin, and the overflow clips.
            self.cursor.x = self.cursor.x.min(right_limit - 1);
            self.scratch.set(Flags::WRAP_PENDING, false);
        }
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        if !self.buf.images.is_empty() {
            let cell = self.shared.cell.as_vec2();
            erase_sixel_overlap(&mut self.buf, cell, start_x, row, written);
        }
    }

    /// Returns the collapsed width of the leading ZWJ-family continuation in
    /// `text`, or 0.
    #[inline]
    fn zwj_merge_cells(&self, text: &str, x: usize) -> usize {
        if !self.zwj_open()
            || !self.lines[self.cursor.y].ends_with_zwj_at(&self.text, self.offset, x)
        {
            return 0;
        }
        let Some(first) = text.chars().next() else {
            return 0;
        };
        if !vtty_width::is_zwj_target(first) {
            return 0;
        }
        // The whole continuation prefix merges: the first char plus its
        // trailing 0-width selectors. The DFA's first width already folds
        // them into the base, so read only the first entry.
        jetfish_line::first_cell_width(text).unwrap_or(0)
    }

    /// Wraps to a fresh line and clears the ZWJ-continuation state.
    #[inline]
    fn break_zwj_continuation(&mut self, merge_cells: &mut usize) {
        self.wrap_newline();
        self.set_zwj_open(false);
        *merge_cells = 0;
    }
}

/// Removes any Sixel image whose extent overlaps the just-written cells.
#[inline]
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
pub(crate) fn erase_sixel_overlap(
    buf: &mut jetfish_shell::BufferState,
    cell: glam::Vec2,
    col: usize,
    row: usize,
    width: usize,
) {
    if buf.images.is_empty() {
        return;
    }
    let end = col.saturating_add(width);
    let mut dead = Vec::new();
    for (id, img) in &buf.images {
        if img.kind != jetfish_image::ImageKind::Sixel {
            continue;
        }
        let ext = img.cell_extent(cell);
        let top = img.anchor.y;
        let left = img.anchor.x;
        let bottom = top.saturating_add(ext.y as usize);
        let right = left.saturating_add(ext.x as usize);
        if row >= top && row < bottom && col < right && end > left {
            dead.push(*id);
        }
    }
    for id in dead {
        buf.delete_image(id);
    }
}
