// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Selection + copy text: extraction for mouse selection, copy-on-select,
//! hyperlinks, and OSC 133.

use std::sync::Arc;

use jetfish_command::Hyperlink;
use jetfish_engine::CellPoint;

use crate::CellScreen;

impl CellScreen {
    /// The hyperlink at a cell (`line` index, `col` cell column), if any.
    #[must_use]
    pub fn hyperlink_at(
        &self,
        line: usize,
        col: usize,
    ) -> Option<Arc<Hyperlink>> {
        self.lines.get(line)?.hyperlink_at(&self.text, self.offset, col)
    }

    /// Append the visible text of `line`'s cells in the column range
    /// `[c0, c1)` to `out`.
    fn push_visible_range(
        &self,
        line: &crate::line::Line,
        c0: usize,
        c1: usize,
        out: &mut String,
    ) {
        let m = line.visible_cells(&self.text, self.offset);
        let mut col = 0_usize;
        for (i, cell) in m.cells.iter().enumerate() {
            let w = cell.width() as usize;
            let cell_end = col + w;
            if col < c1 && cell_end > c0 {
                out.push(cell.ch());
                if let Some(cm) = m.combining(i) {
                    out.push_str(cm);
                }
            }
            col = cell_end;
            if col >= c1 {
                break;
            }
        }
    }

    /// Expand a cell position to its word boundaries for double-click
    /// selection: the left edge is just after the last boundary char before
    /// `col`, the right edge is at the next boundary char.
    #[must_use]
    pub fn semantic_word_bounds(
        &self,
        col: usize,
        line: usize,
    ) -> (usize, usize) {
        let Some(line_data) = self.lines.get(line) else {
            return (col, col);
        };
        let text = line_data.text(&self.text, self.offset);
        if text.is_empty() {
            return (0, 0);
        }
        jetfish_protocol::semantic_word_bounds(&text, col)
    }

    /// The absolute line range of the logical line containing `line`:
    /// soft-wrapped continuation rows are included (the forward `wrapped`
    /// flag). Returns `(start, end_exclusive)` for triple-click selection.
    #[must_use]
    pub fn semantic_line_bounds(&self, line: usize) -> (usize, usize) {
        let mut start = line;
        while start > 0
            && self.lines.get(start - 1).is_some_and(|l| l.wrapped())
        {
            start -= 1;
        }
        let mut end = line;
        while end < self.lines.len() && self.lines[end].wrapped() {
            end += 1;
        }
        (start, (end + 1).min(self.lines.len()))
    }

    /// The logical-line index of a physical row: the count of non-wrapped
    /// rows before the logical line's start (so a wrapped continuation row
    /// shares its start row's index). Reflow-invariant across width resizes.
    #[must_use]
    pub fn logical_line_index(&self, line: usize) -> usize {
        let (start, _) = self.semantic_line_bounds(line);
        self.lines
            .iter()
            .take(start.min(self.lines.len()))
            .filter(|l| !l.wrapped())
            .count()
    }

    /// The first physical row of logical line `index`: the row that starts
    /// the logical line (row 0, or a row whose predecessor does not wrap
    /// into it). A row with `wrapped` is itself a continuation of the line
    /// above, so it is not a start.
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
        self.lines.len().saturating_sub(1)
    }

    /// The byte offset within the logical line (joined across its wrapped
    /// rows) of cell column `col` in physical row `line`. A reflow-invariant
    /// anchor for selection.
    #[must_use]
    pub fn byte_offset_at_col(&self, line: usize, col: usize) -> usize {
        let (start, _) = self.semantic_line_bounds(line);
        // Columns before `line` within the logical line (wide chars count
        // their full cell width).
        let mut cols_before = 0;
        for r in start..line {
            let m = self.visible_cells_at(r);
            cols_before +=
                m.cells.iter().map(|c| c.width() as usize).sum::<usize>();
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

    /// The (physical row, cell column) of a byte offset within the logical
    /// line starting at physical row `line`. The column is relative to the
    /// returned row's left edge.
    #[must_use]
    pub fn col_at_byte_offset(
        &self,
        line: usize,
        byte_offset: usize,
    ) -> (usize, usize) {
        let (_, end) = self.semantic_line_bounds(line);
        let mut byte = 0;
        let mut col_abs = 0;
        for r in line..end {
            let row_start_col = col_abs;
            let m = self.visible_cells_at(r);
            for (i, cell) in m.cells.iter().enumerate() {
                let cell_byte_len = cell.ch().len_utf8()
                    + m.combining(i).map_or(0, |c| c.len());
                if byte_offset < byte + cell_byte_len {
                    return (r, col_abs - row_start_col);
                }
                byte += cell_byte_len;
                col_abs += cell.width() as usize;
            }
        }
        (end.saturating_sub(1), col_abs)
    }

    /// Total UTF-8 bytes of all line text.
    #[must_use]
    pub fn text_bytes(&self) -> usize {
        self.lines.iter().map(|l| l.text(&self.text, self.offset).len()).sum()
    }

    /// Extract the text of a linear selection between two absolute cells
    /// ([`CellPoint`]s, 0-based), newline-joined. Column bounds are
    /// cell-accurate: a wide char overlapping either edge is included whole,
    /// and combining marks travel with their base char.
    #[must_use]
    pub fn selection_text(
        &self,
        anchor: CellPoint,
        active: CellPoint,
    ) -> String {
        let (s, e) = if anchor.line < active.line
            || (anchor.line == active.line && anchor.col <= active.col)
        {
            (anchor, active)
        } else {
            (active, anchor)
        };
        let mut out = String::new();
        for abs_line in s.line..=e.line {
            let Some(line) = self.lines.get(abs_line) else {
                break;
            };
            // A row whose predecessor soft-wraps into it is a continuation of
            // the same logical line: copy it without a newline. Explicit rows
            // still separate on `\n`.
            if abs_line != s.line
                && (abs_line == 0 || !self.lines[abs_line - 1].wrapped())
            {
                out.push('\n');
            }
            let c0 = if abs_line == s.line { s.col as usize } else { 0 };
            let c1 = if abs_line == e.line {
                e.col as usize + 1
            } else {
                usize::MAX
            };
            self.push_visible_range(line, c0, c1, &mut out);
        }
        out
    }

    /// Extract the text of a rectangular selection (Alt+drag) between two
    /// absolute cells: each row between the anchor and active rows contributes
    /// its columns `[left..=right]`, newline-joined: column-wise copy.
    #[must_use]
    pub fn selection_text_rectangle(
        &self,
        anchor: CellPoint,
        active: CellPoint,
    ) -> String {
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

    /// Newline-join the text of `self.lines[start..end]`, or `None` when
    /// `start` is unset or the range is empty (the shared body behind
    /// `command_output_text` and `command_text`).
    fn command_range_text(
        &self,
        start: Option<usize>,
        end: Option<usize>,
    ) -> Option<String> {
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

    /// The most recent command's output: from the last OSC 133 `C` (output
    /// start) to the last `A` (prompt start), so a caller can cut one
    /// command out of the transcript without guessing at the prompt's shape.
    /// `None` when no command has run or its rows have scrolled off.
    #[must_use]
    pub fn command_output_text(&self) -> Option<String> {
        self.command_range_text(self.output_start_row, self.prompt_start_row)
    }

    /// The text of the most recent command the user typed: from the last
    /// OSC 133 `B` (input start) to the last `C` (output start). `None` when
    /// no command has run or its rows have scrolled off.
    #[must_use]
    pub fn command_text(&self) -> Option<String> {
        self.command_range_text(self.input_start_row, self.output_start_row)
    }
}
