// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Scroll, scrollbar and wheel-momentum state.

use crate::utils::time::Timer;

/// The scroll + scrollbar + wheel-momentum state.
pub(crate) struct ScrollState {
    pub(crate) y: f32,
    pub(crate) dirty: bool,
    pub(crate) target: f32,
    pub(crate) drag: bool,
    pub(crate) drag_offset: f32,
    pub(crate) activity: Timer,
    pub(crate) last_to_bottom: Timer,
    pub(crate) alpha: f32,
    pub(crate) wheel_accum: f32,
}

impl ScrollState {
    pub(crate) fn new() -> Self {
        Self {
            y: 0.0,
            dirty: false,
            target: 0.0,
            drag: false,
            drag_offset: 0.0,
            activity: Timer::started(std::time::Duration::from_secs(10)),
            last_to_bottom: Timer::started(std::time::Duration::from_secs(10)),
            alpha: 0.0,
            wheel_accum: 0.0,
        }
    }
}

use super::*;

impl TerminalSurface {
    /// Jumps the scroll target to `target` px from the bottom; `0` is the
    /// prompt, `f32::MAX` the scrollback top.
    pub(crate) fn scroll_to(&mut self, target: f32) {
        let max_scroll = self.max_scroll();
        if max_scroll <= 0.0 {
            return;
        }
        self.scroll.target = target.clamp(0.0, max_scroll);
        self.scroll.activity = Timer::now();
        self.scroll.dirty = true;
        self.request_redraw();
    }

    /// Scrolls to the input line when the cursor has left the viewport.
    pub(crate) fn scroll_to_input_if_offscreen(&mut self) {
        // Main-screen only; the alt screen has no scrollback.
        if self.engine.is_alt() {
            return;
        }
        let cell_h = self.engine.cell_size().y;
        let rows = self.engine.rows();
        if cell_h <= 0.0 || rows == 0 {
            return;
        }
        let cursor_row = self.engine.cursor_cell().y as usize;
        let offscreen_lines = rows.saturating_sub(cursor_row);
        if self.scroll.target >= offscreen_lines as f32 * cell_h {
            self.scroll_to(0.0);
            // Cancel the trackpad's inertial scroll.
            self.scroll.wheel_accum = 0.0;
            self.scroll.last_to_bottom = Timer::now();
        }
    }

    /// Applies a scroll delta, physical px to the scroll target, clamping
    /// to the scrollable range and marking a coalesced relayout.
    pub(crate) fn apply_scroll(&mut self, amount: f32) {
        // The alt screen and MAIN TUI overlay have no user scrollback.
        if self.engine.is_alt() || self.engine.is_main_tui() {
            return;
        }
        let max_scroll = self.max_scroll();
        // Nothing to scroll; forward the wheel to the child.
        if max_scroll <= 0.0 {
            return;
        }
        // Wheel down scrolls toward older content; wheel up toward the bottom.
        self.scroll.target = (self.scroll.target + amount).clamp(0.0, max_scroll);
        self.scroll.activity = Timer::now();
        self.scroll.dirty = true;
        self.request_redraw();
    }

    /// Returns `true` if the wheel should be ignored right now.
    pub(crate) fn scroll_suppressed(&self) -> bool {
        !self.resize.last.finished(RESIZE_SCROLL_DEBOUNCE)
            || !self.scroll.last_to_bottom.finished(SCROLL_TO_INPUT_DEBOUNCE)
    }

    pub(crate) fn handle_scroll(&mut self, ev: &winit::event::WindowEvent) {
        if let winit::event::WindowEvent::MouseWheel { delta, .. } = ev {
            log::info!(target: "wheel", "delta={delta:?}");
        }
        // Wheel events also go to the engine, `SGR`/X10.
        self.forward_mouse(ev);
        // Resize and scroll-to-input suppress wheel deltas briefly.
        if self.scroll_suppressed() {
            return;
        }
        let winit::event::WindowEvent::MouseWheel { delta, .. } = ev else {
            return;
        };
        // LineDelta is wheel notches; PixelDelta is trackpad pixels.
        let cell_h = self.engine.cell_size().y.max(1.0);
        let amount: f32 = match *delta {
            winit::event::MouseScrollDelta::LineDelta(_, y) => y * cell_h,
            winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
            _ => 0.0,
        };
        // Natural scrolling reports swipe-up as a negative delta.
        self.apply_scroll(amount);

        // Shift the selection with the wheel on the alt screen.
        if self.engine.is_alt()
            && self.selection.anchor.is_some()
            && self.selection.mode == SelectionMode::Cell
        {
            let lines = (amount / cell_h).round() as i64;
            if lines != 0 {
                let rows = self.engine.rows().max(1) as i64;
                let shift = |p: CellPoint| CellPoint {
                    col: p.col,
                    line: (p.line as i64 + lines).clamp(0, rows - 1) as usize,
                };
                self.selection.anchor = self.selection.anchor.map(shift);
                self.selection.active = self.selection.active.map(shift);
                self.overlay_dirty = true;
                self.request_redraw();
            }
        } else if self.selection.selecting && self.selection.mode == SelectionMode::Cell {
            // Follow the cell under the cursor as the scrollback moves.
            let new_scroll = self.scroll.target;
            let local = self.local_cursor(self.input.cursor.x, self.input.cursor.y);
            let cell =
                viewport_cell_at(local, self.engine.cell_size(), self.content_shift(new_scroll));
            let abs = self.engine.viewport_start_line(new_scroll) + cell.y as usize;
            let point = CellPoint { col: cell.x, line: abs };
            if self.selection.active != Some(point) {
                self.selection.active = Some(point);
                self.overlay_dirty = true;
            }
        }
    }

    /// Computes the scrollbar geometry for this surface.
    pub(crate) fn scrollbar_geometry(&self) -> Option<Scrollbar> {
        let viewport = self.inner_size(self.size);
        Scrollbar::new(
            viewport,
            self.engine.full_height(),
            self.scroll.y,
            self.engine.cell_size().y,
            self.scale_factor,
        )
    }

    /// Computes the overlay scrollbar, track + thumb in viewport coords,
    /// with rounded corners and fade.
    pub(crate) fn scrollbar(&self) -> Vec<Primitive> {
        // Only the cursor or hovered pane shows a scrollbar.
        if (!self.focused && !self.hovered) || self.engine.is_alt() || self.engine.is_main_tui() {
            return Vec::new();
        }
        // The overlay is drawn only while its opacity is non-zero.
        let alpha = self.scroll.alpha;
        if alpha <= 0.0 {
            return Vec::new();
        }
        let Some(geom) = self.scrollbar_geometry() else {
            return Vec::new();
        };
        // Offset Y by the top padding; X anchors to the surface right edge.
        let thumb = geom.thumb;
        let thumb = Primitive::rounded(
            scrollbar_thumb_x(self.size.x, thumb.size.x, self.scale_factor),
            thumb.pos.y + self.pad().y,
            thumb.size.x,
            thumb.size.y,
            vtty::rgba_to_u32([
                jetfish_gpu::config::SCROLLBAR_COLOR[0],
                jetfish_gpu::config::SCROLLBAR_COLOR[1],
                jetfish_gpu::config::SCROLLBAR_COLOR[2],
                alpha,
            ]),
        );
        vec![thumb]
    }

    /// Returns the split divider lines on this surface's left and top edges,
    /// in its local coords.
    pub(crate) fn split_lines(&self) -> Vec<Primitive> {
        let w = self.size.x;
        let h = self.size.y;
        let [r, g, b, _] = self.engine.default_fg();
        let color = [r, g, b, 0.1];
        let mut lines = Vec::new();
        if self.rect.x > 0.0 {
            lines.push(Primitive::solid(
                0.0,
                0.0,
                jetfish_gpu::config::SPLIT_LINE_WIDTH as f32,
                h.ceil(),
                vtty::rgba_to_u32(color),
            ));
        }
        if self.rect.y > 0.0 {
            lines.push(Primitive::solid(
                0.0,
                0.0,
                w.ceil(),
                jetfish_gpu::config::SPLIT_LINE_WIDTH as f32,
                vtty::rgba_to_u32(color),
            ));
        }
        lines
    }

    /// Returns the overlay, scrollbar and split dividers, kept apart from the
    /// selection tint.
    #[fastrace::trace]
    pub(crate) fn overlay(&self) -> (Vec<Primitive>, Vec<Primitive>) {
        let selection = self.selection_rects();
        let mut ui = self.scrollbar();
        ui.extend(self.split_lines());
        (selection, ui)
    }

    /// Auto-scrolls a selection drag at the viewport edge.
    ///
    /// Returns `true` when it scrolled.
    #[fastrace::trace]
    pub(crate) fn selection_drag_autoscroll(&mut self) -> bool {
        if !self.selection.selecting || self.selection.mode != SelectionMode::Cell {
            return false;
        }
        let viewport_h = self.size.y;
        let local = self.local_cursor(self.input.cursor.x, self.input.cursor.y);
        let beyond_top = local.y < 0.0;
        let beyond_bottom = viewport_h > 0.0 && local.y >= viewport_h;
        if !beyond_top && !beyond_bottom {
            return false;
        }
        // Scroll toward the overflowed edge.
        if self.engine.is_alt() {
            // Forward a synthesized wheel to the child.
            let b = if beyond_bottom {
                crate::MouseButton::WheelDown
            } else {
                crate::MouseButton::WheelUp
            };
            self.forward_mouse_at(b, true, self.input.cursor.x, self.input.cursor.y);
        } else {
            let cell_h = self.engine.cell_size().y.max(1.0);
            let delta = if beyond_bottom { -cell_h } else { cell_h };
            self.apply_scroll(delta);
        }
        // Clamp the active edge to the overflowed edge row.
        let rows = self.engine.rows().max(1) as u16;
        let cell = self.active_cell_at_viewport(self.input.cursor.x, self.input.cursor.y);
        let y = if beyond_bottom { rows - 1 } else { 0 };
        let abs = self.engine.viewport_start_line(self.scroll.y) + y as usize;
        let point = CellPoint { col: cell.x, line: abs };
        if self.selection.active != Some(point) {
            self.selection.active = Some(point);
            self.overlay_dirty = true;
        }
        self.request_redraw();
        true
    }

    pub(crate) fn update_scroll(&mut self) {
        // Auto-scroll a selection drag at the viewport edge.
        self.selection_drag_autoscroll();
        // Scrolling follows the target directly.
        let max = self.max_scroll();
        self.scroll.target = self.scroll.target.clamp(0.0, max);
        self.scroll.y = self.scroll.target;
        // Same condition as `scrollbar_show()`, so the alpha never disagrees.
        self.scroll.alpha = if self.scrollbar_show() { 1.0 } else { 0.0 };
    }

    /// Returns the maximum scroll offset, 0 is bottom, max = top.
    pub(crate) fn max_scroll(&self) -> f32 {
        let viewport_h = self.inner_size(self.size).y;
        self.snapped_max_scroll(viewport_h)
    }

    /// Returns `true` if the content overflows the viewport, used for the bottom-
    /// anchor.
    pub(crate) fn raw_overflows(&self) -> bool {
        let viewport_h = self.inner_size(self.size).y;
        snapped_scroll_max(self.engine.full_height(), viewport_h, self.engine.cell_size().y) > 0.0
    }

    /// Keeps a MAIN TUI box in view by following its query cursor.
    pub(crate) fn follow_tui_box(&mut self) {
        if !self.engine.is_main_tui() {
            return;
        }
        let cell_h = self.engine.cell_size().y.max(1.0);
        let total_lines = (self.engine.full_height() / cell_h).floor();
        let rows = self.engine.rows() as f32;
        let box_top = self.engine.cursor_abs_row() - 1.0;
        let follow = ((total_lines - rows - box_top).max(0.0) * cell_h).min(self.max_scroll());
        if self.scroll.y < follow {
            self.scroll.y = follow;
            self.scroll.target = follow;
            self.scroll.dirty = true;
        }
    }

    /// Returns the padding-adjusted inner extent, the grid's physical size,
    /// derived from the window's full size and the configured padding.
    pub(crate) fn inner_size(&self, size: Vec2) -> Vec2 {
        let s = self.scale_factor.max(f32::EPSILON);
        let pad = Vec2::new(
            (self.padding.left + self.padding.right) * s,
            (self.padding.top + self.padding.bottom) * s,
        )
        .round();
        (size - pad).max(Vec2::ZERO)
    }

    /// Returns the top-left content offset in physical px, top padding.
    pub(crate) fn pad(&self) -> Vec2 {
        Vec2::new(self.padding.left * self.scale_factor, self.padding.top * self.scale_factor)
    }

    /// Returns the vertical offset of the content's top within the grid
    /// viewport.
    pub(crate) fn content_shift(&self, scroll_y: f32) -> f32 {
        let cell_h = self.engine.cell_size().y.max(1.0);
        // Cell rendering is whole-line aligned, so hit-testing must not
        // subtract the sub-cell remainder.
        if scroll_y >= cell_h {
            return 0.0;
        }
        if self.max_scroll() > 0.0 {
            let inner_h = self.inner_size(self.size).y;
            let grid_h = self.engine.rows() as f32 * cell_h;
            return (inner_h - grid_h).max(0.0);
        }
        0.0
    }

    /// Clamps `scroll_y` to the snapped range.
    pub(crate) fn clamp_scroll(&mut self, viewport_h: f32) {
        self.scroll.y = self.scroll.y.min(self.snapped_max_scroll(viewport_h));
        debug_assert!(self.scroll.y >= 0.0, "scroll_y went negative");
    }

    /// Returns the scrollable range, snapped to whole cells.
    pub(crate) fn snapped_max_scroll(&self, viewport_h: f32) -> f32 {
        snapped_scroll_max(self.engine.full_height(), viewport_h, self.engine.cell_size().y)
    }

    /// Returns `true` if the scrollbar should be visible.
    pub(crate) fn scrollbar_show(&self) -> bool {
        (self.focused || self.hovered)
            && self.scroll.activity.elapsed_secs_f32() < SCROLLBAR_FADE_SECS
            && self.resize.last.finished(RESIZE_SCROLL_DEBOUNCE)
    }

    /// Maps a thumb-top y, viewport coords back to a scroll offset.
    pub(crate) fn scroll_from_thumb_top(&self, thumb_top: f32) -> f32 {
        let Some(geom) = self.scrollbar_geometry() else {
            return 0.0;
        };
        geom.scroll_from_thumb_top(thumb_top)
    }
}
