// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Reflow: linewrapped-aware re-wrap on resize.

use std::collections::VecDeque;

use jetfish_log::log;

use super::{CellScreen, Flags};
use super::{clamp_row, push_logical};
use crate::line::{Line, Materialized};

impl CellScreen {
    /// Reflow wrapped lines to the new width (linewrapped-aware resize).
    /// Rows whose content was split by autowrap are re-joined and re-split at
    /// `new_cols`, and the cursor's *logical* position is preserved.
    pub(crate) fn reflow(&mut self, new_cols: usize) {
        self.reflow_impl(new_cols, None);
    }

    /// Reflow only the scrollback and leave the overlay rows untouched: a
    /// MAIN-screen sync TUI (fzf/zi) redraws its own box on SIGWINCH, so
    /// re-wrapping its positioned rows would break them. The overlay is the
    /// bottom ~45% (fzf's `--height=45%`), measured from the cursor up.
    pub(crate) fn reflow_clip_viewport(&mut self, new_cols: usize) {
        // The TUI's box top is one row above the cursor: fzf's erase does
        // `CSI 1A` before `CSI J`, then prints the box border at that row.
        // Clip from there so the border is never re-wrapped (the repeated
        // `┌` dirty). Everything above re-wraps (the shell history).
        self.reflow_clip_from(new_cols, self.cursor.y.saturating_sub(1));
    }

    /// Re-wrap everything above `clip_from` and leave `clip_from..` (the
    /// app's live rows) untouched.
    pub(crate) fn reflow_clip_from(
        &mut self,
        new_cols: usize,
        clip_from: usize,
    ) {
        let dump = |i: usize| -> String {
            self.lines
                .get(i)
                .map(|l| l.text(&self.text, self.offset))
                .unwrap_or_default()
        };
        let trunc = |s: &str| -> String { s.chars().take(30).collect() };
        log!(
            "resize",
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

        // Re-wrap the whole buffer (scrollback + viewport), like Foot/xterm:
        // viewport-only re-wrapping pushed narrow rows into the scrollback that
        // never re-joined on widen, and the drifted re-anchor made the shell's
        // `CSI J` prompt redraw erase history.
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
            self.cursor.x
                + col_offset
                + usize::from(self.scratch.contains(Flags::WRAP_PENDING)),
            log_row,
        );
        // The prompt marker's logical row, computed from `prompt_start_row`
        // itself (the number of non-wrapped rows before it). The marker is the
        // anchor: the shell redraw keeps it fresh, and the reflow preserves
        // it by logical row.
        let prompt_log_row = self.prompt_start_row.map(|r| {
            self.lines
                .iter()
                .take(r.min(self.lines.len()))
                .filter(|l| !l.wrapped())
                .count()
        });

        // Bottom-relative anchor: the input line stays a fixed distance from the
        // viewport bottom, so preserve the rows below the cursor instead of
        // counting logical rows from the top.
        let viewport_start = clip_from.unwrap_or_else(|| {
            old_lines.saturating_sub(self.shared.grid.y.max(1))
        });
        let cursor_rel_viewport = self.cursor.y.saturating_sub(viewport_start);
        let remaining_rows = (old_lines - viewport_start)
            .saturating_sub(cursor_rel_viewport + 1);

        let old = core::mem::take(&mut self.lines);
        let mut old = old;
        // A sync TUI's viewport rows are its own live overlay: split them off
        // so the re-wrap below only touches the scrollback, then re-append
        // them unchanged (the rendering clips them to the new width).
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
            total_cells +=
                cells.iter().map(|c| c.width() as usize).sum::<usize>();
            logical.merge(cells);
            if line.wrapped() {
                continue;
            }
            // Trim the trailing blank padding (the EL/ED-erased gaps with
            // the default background) before re-splitting: the reflow finds
            // the last non-empty cell and never re-wraps the trailing
            // blanks into extra blank rows.
            push_logical(
                &mut out,
                &mut logical,
                arena,
                offset,
                styles,
                new_cols,
            );
        }
        // A trailing soft-wrapped run (last row was `wrapped`) still holds
        // cells in `logical`; flush it. A non-wrapped last row was already
        // flushed in the loop, so an empty `logical` here means nothing to do.
        if !logical.is_empty() {
            push_logical(
                &mut out,
                &mut logical,
                arena,
                offset,
                styles,
                new_cols,
            );
        }
        out.extend(viewport);
        self.lines = out;
        let out_cells: usize = self.lines.iter().map(|l| l.len()).sum();
        log!(
            "reflow",
            "reflow cols={}->{} lines={}->{} cells={}->{}",
            self.shared.grid.x,
            new_cols,
            old_lines,
            self.lines.len(),
            total_cells,
            out_cells
        );

        // Recompute the cursor. With a shell prompt (OSC 133) the input line
        // is bottom-anchored, so use the bottom-relative anchor (keep
        // `remaining_rows` rows below it). Without a prompt, fall back to the
        // top-down logical-row walk (plain reflow / tests).
        let (log_col, log_row) = cursor_log;
        let mut row = if self.prompt_start_row.is_some() {
            self.lines.len().saturating_sub(remaining_rows + 1)
        } else {
            self.physical_row_for_logical(log_row)
        };
        let mut col = log_col;
        while row < self.lines.len()
            && col >= new_cols
            && self.lines[row].wrapped()
        {
            col -= new_cols;
            row += 1;
        }
        self.cursor.y = clamp_row(row, self.last_line_index());
        // Recomputed wrap: the cursor is one-past the edge when the unclamped
        // logical column still lands at/beyond the row width.
        self.scratch.set(Flags::WRAP_PENDING, col >= new_cols);
        self.cursor.x = col.min(new_cols.saturating_sub(1));
        // Re-anchor the prompt marker through the reflow (the logical row ->
        // the new visual row), so `clear_prompt_for_redraw` still blanks the
        // current prompt instead of the stale old row range.
        let Some(log) = prompt_log_row else {
            return;
        };
        self.prompt_start_row = Some(self.physical_row_for_logical(log));
        self.scratch.set(Flags::PROMPT_REFLOWED, true);
    }
}
