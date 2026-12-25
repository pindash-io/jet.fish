// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Mouse-to-cell and packed-cell coordinate mapping.

use super::*;

impl TerminalSurface {
    /// Maps a window-space cursor to surface-local physical px.
    pub(crate) fn surface_cursor(&self, wx: f32, wy: f32) -> Vec2 {
        // Scale the normalized offset by the window size, not the surface's
        // `config`.
        let window_size =
            self.window.surface_size().map_or(Vec2::ONE, |(w, h)| Vec2::new(w as f32, h as f32));
        split_local_cursor(window_size, self.rect, Vec2::new(wx, wy))
    }

    pub(crate) fn local_cursor(&self, wx: f32, wy: f32) -> Vec2 {
        // Subtract the padding before mapping to a cell.
        self.surface_cursor(wx, wy) - self.pad()
    }

    /// Maps window coords to the grid cell they hover, with the padding and
    /// the alt-grid vscale applied.
    pub(crate) fn mouse_cell(&self, wx: f32, wy: f32) -> U16Vec2 {
        self.mouse_cell_impl(wx, wy, false)
    }

    /// Returns the sub-cell variant for the motion forwarded to the child.
    pub(crate) fn mouse_cell_sub(&self, wx: f32, wy: f32) -> U16Vec2 {
        self.mouse_cell_impl(wx, wy, true)
    }

    pub(crate) fn mouse_cell_impl(&self, wx: f32, wy: f32, sub_cell: bool) -> U16Vec2 {
        let local = self.local_cursor(wx, wy);
        let vscale = self.effective_vscale();
        let local = Vec2::new(local.x, local.y / vscale);
        let mono = self.engine.cell_at(local, self.scroll.y);
        // The column reverse-maps through the rendered glyphs.
        let cell_h = self.engine.cell_size().y.max(1.0);
        let scroll_lines = (self.scroll.y / cell_h).floor().max(0.0) as u16;
        let viewport_row = mono.y.saturating_sub(scroll_lines);
        let col = if sub_cell {
            self.packed_cell_col_sub(local.x, viewport_row).unwrap_or(mono.x)
        } else {
            self.packed_cell_col(local.x, viewport_row).unwrap_or(mono.x)
        };
        U16Vec2::new(col, mono.y)
    }

    /// Maps a window-space cursor to the mono grid cell it hovers, before
    /// packed-glyph reverse-mapping: `(grid_col, viewport_row)`.
    pub(crate) fn grid_cell(&self, wx: f32, wy: f32) -> U16Vec2 {
        let cell = self.engine.cell_size();
        let local = self.local_cursor(wx, wy);
        let vscale = self.effective_vscale();
        viewport_cell_at(
            local,
            Vec2::new(cell.x, cell.y * vscale),
            self.content_shift(self.scroll.y),
        )
    }

    /// Maps a window-space cursor to a 0-based cell in the visible viewport,
    /// row 0 = top, for text selection.
    pub(crate) fn cell_at_viewport(&self, cx: f32, cy: f32) -> U16Vec2 {
        let mono = self.grid_cell(cx, cy);
        let local = self.local_cursor(cx, cy);
        let col = self.packed_cell_col(local.x, mono.y).unwrap_or(mono.x);
        U16Vec2::new(col, mono.y)
    }

    /// Maps to a cell like `cell_at_viewport`, but the active selection edge
    /// lands on the sub-cell under the pointer.
    pub(crate) fn active_cell_at_viewport(&self, cx: f32, cy: f32) -> U16Vec2 {
        let mono = self.grid_cell(cx, cy);
        let local = self.local_cursor(cx, cy);
        let col = self.packed_cell_col_sub(local.x, mono.y).unwrap_or(mono.x);
        U16Vec2::new(col, mono.y)
    }

    /// Returns the packed cell column under grid x `x` on viewport `row`, or
    /// `None` when the row has no rendered glyphs.
    pub(crate) fn packed_cell_col(&self, x: f32, row: u16) -> Option<u16> {
        self.packed_cell_col_impl(x, row, false)
    }

    /// Returns the sub-cell variant.
    pub(crate) fn packed_cell_col_sub(&self, x: f32, row: u16) -> Option<u16> {
        self.packed_cell_col_impl(x, row, true)
    }

    pub(crate) fn packed_cell_col_impl(&self, x: f32, row: u16, sub_cell: bool) -> Option<u16> {
        let cell_size = self.engine.cell_size().max(Vec2::ONE);
        let cw = cell_size.x;
        let ch = cell_size.y;
        let mut best: Option<(u16, f32)> = None;
        let mut last_end = f32::NEG_INFINITY;
        let mut last_col = 0;
        for g in self.cache.cached_glyphs.iter().filter_map(|p| p.glyph()) {
            if (g.pos.y / ch).floor() as u16 != row {
                continue;
            }
            // The width-table cell span is authoritative; fall back to the advance
            // when `cells == 0`.
            let cells = if g.cells > 0 {
                u16::from(g.cells)
            } else {
                (g.advance / cw).round().max(1.0) as u16
            };
            let origin = g.packed_end - g.advance;
            let end = g.packed_end;
            if end > last_end {
                last_end = end;
                last_col = g.cell_col as u16 + if sub_cell { cells - 1 } else { 0 };
            }
            // The pointer maps to the glyph whose advance rect contains it; the
            // leftmost origin wins when two overlap.
            if origin <= x && x < end && best.is_none_or(|(_, o)| origin < o) {
                let col = if sub_cell {
                    let offset = ((x - origin) / cw).floor().max(0.0) as u16;
                    g.cell_col as u16 + offset.min(cells.saturating_sub(1))
                } else {
                    g.cell_col as u16
                };
                best = Some((col, origin));
            }
        }
        if let Some((col, _)) = best {
            return Some(col);
        }
        // Past the run, keep the cell grid going from the last glyph's extent.
        if last_end > f32::NEG_INFINITY && x >= last_end {
            return Some(last_col + 1 + ((x - last_end) / cw).floor() as u16);
        }
        None
    }
}
