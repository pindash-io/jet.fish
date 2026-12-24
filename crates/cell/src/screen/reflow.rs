// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Reflow.
//!
//! Linewrapped-aware re-wrap on resize.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use jetfish_line::{Line, Materialized};
use log::info;

use super::{CellScreen, Flags, clamp_row, push_logical};

impl CellScreen {
    /// Reflows wrapped lines to the new width, preserving the cursor's
    /// logical position.
    pub(crate) fn reflow(&mut self, new_cols: usize) {
        self.reflow_impl(new_cols, None);
    }

    /// Reflows only the scrollback, leaving the overlay rows untouched.
    pub(crate) fn reflow_clip_viewport(&mut self, new_cols: usize) {
        // The box top is one row above the cursor, fzf erases with `CSI 1A`.
        // Clip from there so the border never re-wraps; history above does.
        self.reflow_clip_from(new_cols, self.cursor.y.saturating_sub(1));
    }

    /// Re-wraps everything above `clip_from` and leaves `clip_from..`, the app's
    /// live rows, untouched.
    pub(crate) fn reflow_clip_from(&mut self, new_cols: usize, clip_from: usize) {
        let dump = |i: usize| -> String {
            self.lines.get(i).map(|l| l.text(&self.text, self.offset)).unwrap_or_default()
        };
        let trunc = |s: &str| -> String { s.chars().take(30).collect() };
        info!(target: "resize",
            "clip cursor={} clip_from={clip_from} top={:?} bottom={:?} last={:?}",
            self.cursor.y,
            trunc(&dump(clip_from)),
            trunc(&dump(self.lines.len().saturating_sub(1))),
            trunc(&dump(self.lines.len().saturating_sub(2))),
        );
        self.reflow_impl(new_cols, Some(clip_from));
    }

    fn reflow_impl(&mut self, new_cols: usize, clip_from: Option<usize>) {
        let old_lines = self.lines.len();

        // Re-wrap the whole buffer like Foot/xterm.
        let cursor_rel = self.cursor.y.min(self.lines.len());
        let mut total_cells = 0_usize;
        let mut col_offset = 0_usize;
        let mut log_row = 0_usize;
        for line in self.lines.iter().take(cursor_rel) {
            if line.wrapped() {
                col_offset += self.shared.grid.x;
            } else {
                col_offset = 0;
                log_row += 1;
            }
        }
        let cursor_log = (
            // `wrap_pending` means the cursor is clamped to the right edge
            // but is logically one cell past the last printed char; add it
            // back so the logical column is correct.
            self.cursor.x + col_offset + usize::from(self.scratch.contains(Flags::WRAP_PENDING)),
            log_row,
        );
        // The marker's logical row, from `prompt_start_row`; the reflow
        // preserves it by logical row.
        let prompt_log_row = self.prompt_start_row.map(|r| {
            self.lines.iter().take(r.min(self.lines.len())).filter(|l| !l.wrapped()).count()
        });

        // The bottom-relative anchor keeps the input line a fixed distance
        // from the viewport bottom, so preserve the rows below the cursor
        // instead of counting logical rows from the top.
        let viewport_start = match clip_from {
            Some(clip) => clip,
            None => old_lines.saturating_sub(self.shared.grid.y.max(1)),
        };
        let cursor_rel_viewport = self.cursor.y.saturating_sub(viewport_start);
        let remaining_rows = (old_lines - viewport_start).saturating_sub(cursor_rel_viewport + 1);

        let mut old = core::mem::take(&mut self.lines);
        // A sync TUI's viewport rows are its own live overlay: split them off
        // so the re-wrap below only touches the scrollback, then re-append
        // them unchanged, the rendering clips them to the new width.
        let viewport: VecDeque<Line> = if let Some(clip_from) = clip_from {
            old.split_off(clip_from)
        } else {
            VecDeque::new()
        };
        let mut out: VecDeque<Line> = VecDeque::new();
        let mut logical: Materialized = Materialized::new(Vec::new());
        let state = self.state_mut();
        let (arena, offset) = (&mut state.text, state.offset);
        let styles = &mut state.styles;
        for line in old {
            let cells = line.visible_cells(arena, offset);
            total_cells += cells.width();
            logical.merge(cells);
            if line.wrapped() {
                continue;
            }
            // Trim trailing blank padding before re-splitting so blanks never
            // re-wrap into extra rows.
            push_logical(&mut out, &mut logical, arena, offset, styles, new_cols);
        }
        // A trailing soft-wrapped run, last row was `wrapped`, still holds
        // cells in `logical`; flush it. A non-wrapped last row was already
        // flushed in the loop, so an empty `logical` here means nothing to do.
        if !logical.is_empty() {
            push_logical(&mut out, &mut logical, arena, offset, styles, new_cols);
        }
        out.extend(viewport);
        self.lines = out;
        let out_cells: usize = self.lines.iter().map(|l| l.len()).sum();
        info!(target: "reflow",
            "reflow cols={}->{} lines={}->{} cells={}->{}",
            self.shared.grid.x,
            new_cols,
            old_lines,
            self.lines.len(),
            total_cells,
            out_cells
        );

        // Recompute the cursor: bottom-anchor with a prompt, else the
        // logical-row walk.
        let (log_col, log_row) = cursor_log;
        let mut row = if self.prompt_start_row.is_some() {
            self.lines.len().saturating_sub(remaining_rows + 1)
        } else {
            self.physical_row_for_logical(log_row)
        };
        let mut col = log_col;
        while row < self.lines.len() && col >= new_cols && self.lines[row].wrapped() {
            col -= new_cols;
            row += 1;
        }
        self.cursor.y = clamp_row(row, self.last_line_index());
        // The recomputed wrap puts the cursor one-past the edge when the
        // unclamped logical column still lands at/beyond the row width.
        self.scratch.set(Flags::WRAP_PENDING, col >= new_cols);
        self.cursor.x = col.min(new_cols.saturating_sub(1));
        // Re-anchor the prompt marker through the reflow, the logical row -> the new
        // visual row, so `clear_prompt_for_redraw` still blanks the current prompt
        // instead of the stale old row range.
        let Some(log) = prompt_log_row else {
            return;
        };
        self.prompt_start_row = Some(self.physical_row_for_logical(log));
        self.scratch.set(Flags::PROMPT_REFLOWED, true);
    }
}
