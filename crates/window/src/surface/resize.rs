// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Resize debounce/coalescing state.

use crate::utils::time::Timer;

/// The resize debounce/coalescing state.
pub(crate) struct ResizeState {
    pub(crate) pending: Option<std::time::Instant>,
    pub(crate) dirty: bool,
    pub(crate) last: Timer,
    pub(crate) last_origin_y: Option<i32>,
    pub(crate) last_move: Timer,
}

impl ResizeState {
    pub(crate) fn new() -> Self {
        Self {
            pending: None,
            dirty: false,
            last: Timer::started(std::time::Duration::from_secs(10)),
            last_origin_y: None,
            last_move: Timer::started(std::time::Duration::from_secs(10)),
        }
    }
}

use super::*;

impl TerminalSurface {
    /// Returns `true` if this resize is a top-edge drag.
    pub(crate) const fn detect_top_resize(
        &self,
        origin_y: Option<i32>,
        old_height: i32,
        new_height: i32,
    ) -> bool {
        match (self.resize.last_origin_y, origin_y) {
            (Some(prev), Some(cur)) => {
                // A top-edge resize keeps the bottom edge fixed.
                cur != prev && (prev + old_height - (cur + new_height)).abs() <= 2
            }
            _ => false,
        }
    }

    /// Runs `resize`, which re-wraps the grid while keeping the selection
    /// on the same text.
    pub(crate) fn resize_with_reanchored_selection(&mut self, resize: impl FnOnce(&mut Self)) {
        let logical_anchor = self.selection.anchor.map(|c| self.engine.logical_anchor(c));
        let logical_active = self.selection.active.map(|c| self.engine.logical_anchor(c));
        resize(self);
        self.selection.anchor = logical_anchor.map(|c| self.engine.physical_anchor(c));
        self.selection.active = logical_active.map(|c| self.engine.physical_anchor(c));
    }

    pub(crate) fn handle_resize(&mut self, width: u32, height: u32) {
        let size = self.inner_size(Vec2::new(width as f32, height as f32));
        log::debug!(target:
            "resize",
            "handle_resize {width}x{height} padding={:?} scale={} inner={}x{}",
            self.padding,
            self.scale_factor,
            size.x,
            size.y
        );
        // The grid sizes from the padding-adjusted inner extent.
        let cell_size = self.engine.cell_size();
        let cell_h = cell_size.y.max(1.0);
        let old_inner = self.inner_size(self.size);
        // Clamp to at least 1 cell.
        let rows_old = (old_inner.y / cell_h).floor().max(1.0);
        let rows_new = (size.y / cell_h).floor().max(1.0);
        // A pixel-only resize does not SIGWINCH the child.
        let grid_changed = resize_changes_grid(old_inner, size, cell_size);

        // Which edge is being dragged?
        let origin_y = self.window.outer_position().map(|(_, y)| y);
        let old_height = self.size.y as i32;
        let top_resize = self.detect_top_resize(origin_y, old_height, height as i32);

        // Apply the engine resize immediately; the selection is re-anchored
        // through logical coordinates.
        self.resize_with_reanchored_selection(|s| {
            s.engine.resize(size);
        });
        // Defer the re-layout to `redraw_layout`, once per frame.
        self.overlay_dirty = true;
        self.resize.dirty = true;
        self.size.x = width as f32;
        self.size.y = height as f32;
        let max_scroll_y = self.snapped_max_scroll(size.y);

        let cursor_abs = self.engine.cursor_abs_row();

        self.scroll.y = anchored_scroll(
            self.scroll.y,
            cell_h,
            rows_old,
            rows_new,
            max_scroll_y,
            self.effective_anchor(),
            top_resize,
            cursor_abs,
        );
        // Snap the sub-cell scroll remainder onto the grid.
        self.scroll.y = (self.scroll.y / cell_h).floor() * cell_h;
        self.scroll.target = self.scroll.y;
        // Keep the scrollbar hidden during the resize.
        self.resize.last_origin_y = origin_y;
        self.resize.last = Timer::now();
        // Keep the cursor steady during the live drag.
        jetfish_globals::Phase::set_resizing(true);
        // `resize_pending` is a quiet-period timer; a pixel-only resize does
        // not SIGWINCH the child.
        if grid_changed && self.resize.pending.is_none() {
            self.resize.pending = Some(self.resize.last.as_instant());
        }
        self.request_redraw();
    }

    /// Returns `true` if this surface fills the whole window, not a split.
    pub(crate) fn is_full_window(&self) -> bool {
        self.rect.z >= 0.999 && self.rect.w >= 0.999
    }
}
