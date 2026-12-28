// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Geometry impl, viewport, scroll range and cell/pixel conversion.

use super::*;

impl Geometry for CellTerm {
    fn cursor_cell(&self) -> U16Vec2 {
        let total = self.db_count() + self.0.state.line_count();
        let rows = self.0.grid().y.max(1) as usize;
        // The cursor's absolute line minus the viewport start is its 0-based
        // row.
        let view_start = if self.0.state.is_alt() { 0 } else { total.saturating_sub(rows) };
        let abs_cursor = self.db_count() + self.0.state.cursor_row();
        let row = abs_cursor.saturating_sub(view_start).min(rows.saturating_sub(1));
        U16Vec2::new(self.0.state.cursor_col() as u16, row as u16)
    }

    fn cursor_width(&self) -> u16 {
        let col = self.0.state.cursor_col();
        let row = self.0.state.cursor_row();
        self.0
            .state
            .lines
            .get(row)
            .and_then(|l| l.cell_width_at(&self.0.state.text, self.0.state.offset, col))
            .map_or(1, u16::from)
    }

    fn full_height(&self) -> f32 {
        // Use the trimmed count so a TUI erase doesn't shrink the history.
        ((self.db_count() + self.scroll_line_count()) as f32) * self.0.cell_size().y
    }

    fn raw_full_height(&self) -> f32 {
        ((self.db_count() + self.0.state.line_count()) as f32) * self.0.cell_size().y
    }

    fn cursor_abs_row(&self) -> f32 {
        (self.db_count() + self.0.state.cursor_row()) as f32
    }

    fn preferred_size(&self) -> UVec2 {
        self.0.preferred_size()
    }

    fn resize(&mut self, size: Vec2) {
        let cell_size = self.0.cell_size();
        let grid = self.0.grid();
        let cells = cells_for_extent(size, cell_size).as_u16vec2();
        let nc = cells.x;
        let nr = cells.y;
        let grid_changed = grid.cmpne(cells);
        let cols_changed = grid_changed.x;
        let rows_changed = grid_changed.y;
        let any_changed = grid_changed.any();
        if any_changed {
            if cols_changed {
                match (self.0.state.is_alt(), self.0.ext.resize.saw_sync) {
                    // Fixed TUI grid: update the width, never reflow.
                    (true, _) => self.0.state.set_cols_alt(nc as usize),
                    // A MAIN TUI drawn with `DEC 2026`: re-wrap the scrollback,
                    // clip the TUI's rows.
                    (false, true) => self.0.state.set_cols_clip(nc as usize),
                    (false, false) => self.0.state.set_cols(nc as usize),
                }
            }
            if rows_changed {
                // A MAIN TUI's blank rows are its own margin: clip, don't drop.
                if self.0.state.is_alt() {
                    self.0.state.set_rows(nr as usize);
                } else if self.0.ext.resize.saw_sync || self.0.ext.resize.post_tui {
                    self.0.state.set_rows_clip(nr as usize);
                } else {
                    self.0.state.set_rows(nr as usize);
                }
            }
            // Only a width change re-wraps the content, so only it invalidates
            // the caches.
            if cols_changed {
                self.0.ext.clear_layout_cache();
                self.0.ext.clear_line_glyphs();
            }
        }
        // Signal on grid changes; the shell's prompt re-print is a no-op.
        let send_winsize = any_changed;
        let now = std::time::Instant::now();
        // `DEC 2048` pixel dims are the whole-cell grid.
        let cell = cell_size;
        let ws = rustix::termios::Winsize {
            ws_row: nr,
            ws_col: nc,
            ws_xpixel: (nc as f32 * cell.x).min(u16::MAX as f32) as u16,
            ws_ypixel: (nr as f32 * cell.y).min(u16::MAX as f32) as u16,
        };
        if send_winsize {
            if self.0.state.is_alt() {
                // Alt screen: send immediately.
                self.0.ext.resize.pending_winsize = None;
                // Hold the frame until the alt TUI's redraw lands.
                self.0.ext.resize.signals |= PollSignals::IMPLICIT_FRAME;
                self.0.ext.resize.frame_armed_at = Some(now);
                // Always update the kernel winsize; `DEC 2048` is an extra
                // report, not a replacement.
                if let Err(e) = rustix::termios::tcsetwinsize(&self.0.pty, ws) {
                    log::warn!(target: "resize", "eng={} tcsetwinsize failed: {e}", self.0.id);
                }
                self.in_band_resize_report(ws);
            } else {
                // Main screen keeps the latest winsize and arms a one-shot
                // timer.
                self.0.ext.resize.pending_winsize = Some(ws);
                if self.0.ext.resize.last_winsize.is_none() {
                    self.0.ext.resize.last_winsize = Some(now);
                }
            }
        }
        // Extend the frame-hold across the whole drag.
        if self.0.state.is_alt() && self.0.ext.resize.signals.implicit_frame() {
            self.0.ext.resize.frame_armed_at = Some(now);
        }
        log::debug!(target: "resize",
            "eng={} SIGWINCH cols={nc} rows={nr} width={} height={} fg={:?} changed={grid_changed} send={send_winsize}",
            self.0.id,
            size.x,
            size.y,
            rustix::termios::tcgetpgrp(&self.0.pty).ok()
        );
        // Resizes re-wrap rows; unchanged lines keep their cached shape.
    }

    fn resize_anchor(&self) -> ScrollAnchor {
        if self.0.state.is_alt() {
            // Top-anchored, no glue so the content doesn't shift.
            ScrollAnchor::Top
        } else {
            ScrollAnchor::Auto
        }
    }

    fn viewport_start_line(&self, scroll_px: f32) -> usize {
        let cell_size = self.0.cell_size();
        let grid = self.0.grid();
        let cell_h = cell_size.y.max(1.0);
        let scroll_lines = (scroll_px / cell_h).floor().max(0.0) as i64;
        // Mirror the layout's total-line count.
        let total_lines = self.db_count() + self.scroll_line_count();
        let rows = grid.y.max(1) as usize;
        let anchor = if self.0.state.is_alt() { ScrollAnchor::Top } else { ScrollAnchor::Bottom };
        visible_range_for(anchor, total_lines, rows, scroll_lines).start
    }

    fn logical_anchor(&self, cell: CellPoint) -> (u32, usize) {
        let col = cell.col;
        let abs_line = cell.line;
        let db = self.db_count();
        let sentinel = col == u16::MAX;
        if abs_line < db {
            // Archived lines are trimmed whole and never re-wrapped: identity.
            return (if sentinel { u32::MAX } else { col as u32 }, abs_line);
        }
        let mem_line = abs_line - db;
        let logical_line = db + self.0.state.logical_line_index(mem_line);
        if sentinel {
            return (u32::MAX, logical_line);
        }
        let byte = self.0.state.byte_offset_at_col(mem_line, col as usize);
        (byte as u32, logical_line)
    }

    fn physical_anchor(&self, logical: (u32, usize)) -> CellPoint {
        let (byte, logical_line) = logical;
        let db = self.db_count();
        if logical_line < db {
            return CellPoint {
                col: if byte == u32::MAX { u16::MAX } else { byte as u16 },
                line: logical_line,
            };
        }
        let mem_line = logical_line - db;
        let start = self.0.state.physical_row_for_logical(mem_line);
        if byte == u32::MAX {
            let (_, end) = self.0.state.semantic_line_bounds(start);
            return CellPoint { col: u16::MAX, line: db + end.saturating_sub(1) };
        }
        let (row, col) = self.0.state.col_at_byte_offset(start, byte as usize);
        CellPoint { col: col as u16, line: db + row }
    }
}
