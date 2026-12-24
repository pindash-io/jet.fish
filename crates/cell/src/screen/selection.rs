// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Selection + copy text.
//!
//! Extraction for mouse selection, copy-on-select, hyperlinks, and `OSC 133`.

use alloc::string::String;
use alloc::sync::Arc;

use jetfish_protocol::{CellPoint, Hyperlink};

use crate::CellScreen;

impl CellScreen {
    /// Returns the hyperlink at a cell, `line` index, `col` cell column, if any.
    #[must_use]
    pub fn hyperlink_at(&self, line: usize, col: usize) -> Option<Arc<Hyperlink>> {
        self.lines.get(line)?.hyperlink_at(col)
    }

    /// Appends the visible text of `line`'s cells in the column
    /// range `[c0, c1)` to `out`.
    fn push_visible_range(
        &self,
        line: &jetfish_line::Line,
        c0: usize,
        c1: usize,
        out: &mut String,
    ) {
        line.visible_cells(&self.text, self.offset).push_range(c0, c1, out);
    }

    /// Expands a cell position to its word boundaries for double-click
    /// selection.
    #[must_use]
    pub fn semantic_word_bounds(&self, col: usize, line: usize) -> (usize, usize) {
        let Some(line_data) = self.lines.get(line) else {
            return (col, col);
        };
        let text = line_data.text(&self.text, self.offset);
        if text.is_empty() {
            return (0, 0);
        }
        jetfish_protocol::semantic_word_bounds(&text, col)
    }

    /// Returns the absolute line range of the logical line containing `line`.
    /// Returns `(start, end_exclusive)`.
    #[must_use]
    pub fn semantic_line_bounds(&self, line: usize) -> (usize, usize) {
        let mut start = line;
        while start > 0 && self.lines.get(start - 1).is_some_and(|l| l.wrapped()) {
            start -= 1;
        }
        let mut end = line;
        while end < self.lines.len() && self.lines[end].wrapped() {
            end += 1;
        }
        (start, (end + 1).min(self.lines.len()))
    }

    /// Returns the logical-line index of a physical row.
    #[must_use]
    pub fn logical_line_index(&self, line: usize) -> usize {
        let (start, _) = self.semantic_line_bounds(line);
        self.lines.iter().take(start.min(self.lines.len())).filter(|l| !l.wrapped()).count()
    }

    /// Returns the first physical row of logical line `index`.
    #[must_use]
    pub fn physical_row_for_logical(&self, index: usize) -> usize {
        let mut logical = 0;
        for i in 0..self.lines.len() {
            let starts = i == 0 || !self.lines[i - 1].wrapped();
            if starts {
                if logical == index {
                    return i;
                }
                logical += 1;
            }
        }
        self.last_line_index()
    }

    /// Returns the byte offset of cell column `col` in physical row `line`.
    #[must_use]
    pub fn byte_offset_at_col(&self, line: usize, col: usize) -> usize {
        let (start, _) = self.semantic_line_bounds(line);
        // Columns before `line` within the logical line, wide chars count their full
        // cell width.
        let mut cols_before = 0;
        for r in start..line {
            let m = self.visible_cells_at(r);
            cols_before += m.width();
        }
        let abs_col = cols_before + col;
        let mut byte = 0;
        let mut col_abs = 0;
        for r in start..=line {
            let m = self.visible_cells_at(r);
            for (i, cell) in m.cells.iter().enumerate() {
                let w = cell.width() as usize;
                let cell_end = col_abs + w;
                if abs_col >= col_abs && abs_col < cell_end {
                    return byte;
                }
                byte += cell.ch().len_utf8();
                if let Some(cm) = m.combining(i) {
                    byte += cm.len();
                }
                col_abs = cell_end;
            }
        }
        byte
    }

    /// Returns the physical row and cell column of a byte offset within the
    /// logical line starting at physical row `line`.
    #[must_use]
    pub fn col_at_byte_offset(&self, line: usize, byte_offset: usize) -> (usize, usize) {
        let (_, end) = self.semantic_line_bounds(line);
        let mut byte = 0;
        let mut col_abs = 0;
        for r in line..end {
            let row_start_col = col_abs;
            let m = self.visible_cells_at(r);
            for (i, cell) in m.cells.iter().enumerate() {
                let cell_byte_len = cell.ch().len_utf8() + m.combining(i).map_or(0, |c| c.len());
                if byte_offset < byte + cell_byte_len {
                    return (r, col_abs - row_start_col);
                }
                byte += cell_byte_len;
                col_abs += cell.width() as usize;
            }
        }
        (end.saturating_sub(1), col_abs)
    }

    /// Returns the total UTF-8 bytes of all line text.
    #[must_use]
    pub fn text_bytes(&self) -> usize {
        self.lines.iter().map(|l| l.text(&self.text, self.offset).len()).sum()
    }

    /// Returns the text of a linear selection between two [`CellPoint`]s,
    /// newline-joined.
    #[must_use]
    pub fn selection_text(&self, anchor: CellPoint, active: CellPoint) -> String {
        let (s, e) = if anchor <= active { (anchor, active) } else { (active, anchor) };
        let mut out = String::new();
        for abs_line in s.line..=e.line {
            let Some(line) = self.lines.get(abs_line) else {
                break;
            };
            // A row whose predecessor soft-wraps into it is a continuation of
            // the same logical line: copy it without a newline. Explicit rows
            // still separate on `\n`.
            if abs_line != s.line && !self.lines[abs_line - 1].wrapped() {
                out.push('\n');
            }
            let c0 = if abs_line == s.line { s.col as usize } else { 0 };
            let c1 = if abs_line == e.line { e.col as usize + 1 } else { usize::MAX };
            self.push_visible_range(line, c0, c1, &mut out);
        }
        out
    }

    /// Returns the text of a rectangular selection between two cells,
    /// newline-joined.
    #[must_use]
    pub fn selection_text_rectangle(&self, anchor: CellPoint, active: CellPoint) -> String {
        let top = anchor.line.min(active.line);
        let bottom = anchor.line.max(active.line);
        let left = anchor.col.min(active.col) as usize;
        let right = anchor.col.max(active.col) as usize;
        let mut out = String::new();
        for abs_line in top..=bottom {
            let Some(line) = self.lines.get(abs_line) else {
                break;
            };
            if abs_line != top {
                out.push('\n');
            }
            self.push_visible_range(line, left, right + 1, &mut out);
        }
        out
    }

    /// The text of `self.lines[start..end]` joined by newlines, or `None`.
    fn command_range_text(&self, start: Option<usize>, end: Option<usize>) -> Option<String> {
        let start = start?;
        let end = end.unwrap_or(self.lines.len());
        if start >= end {
            return None;
        }
        let mut out = String::new();
        for abs_line in start..end {
            if abs_line != start {
                out.push('\n');
            }
            if let Some(line) = self.lines.get(abs_line) {
                out.push_str(&line.text(&self.text, self.offset));
            }
        }
        Some(out)
    }

    /// Returns the most recent command's output, the last `OSC 133` `C` to `A`.
    #[must_use]
    pub fn command_output_text(&self) -> Option<String> {
        self.command_range_text(self.output_start_row, self.prompt_start_row)
    }

    /// Returns the most recent command's input, the last `OSC 133` `B` to `C`.
    #[must_use]
    pub fn command_text(&self) -> Option<String> {
        self.command_range_text(self.input_start_row, self.output_start_row)
    }
}
