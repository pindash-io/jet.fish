// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Tab/split shell, tabs, focus, and scroll routing, without the OS
//! window or GPU resources.

use glam::{Vec2, Vec4};

use super::Tab;
use crate::TerminalSurface;

/// The tab/split shell, testable without a window.
pub(crate) struct TabShell {
    pub(crate) tabs: Vec<Tab>,
    /// The active tab index.
    pub(crate) active_idx: usize,
    /// The id of the surface that owns the current scroll gesture.
    pub(crate) scroll_owner: Option<u64>,
    /// The last known cursor position in window px.
    pub(crate) cursor_pos: Option<Vec2>,
}

impl TabShell {
    /// Creates a shell with the given tabs.
    pub(crate) const fn new(tabs: Vec<Tab>) -> Self {
        Self { tabs, active_idx: 0, scroll_owner: None, cursor_pos: None }
    }

    /// Returns the active tab, or `None` when there are no tabs.
    pub(crate) fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active_idx)
    }

    /// Returns the active tab, mutable, or `None` when there are no tabs.
    pub(crate) fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active_idx)
    }

    /// Returns the active tab's surfaces.
    pub(crate) fn active_surfaces(&self) -> impl Iterator<Item = &TerminalSurface> {
        self.active_tab().into_iter().flat_map(|t| t.surfaces.iter())
    }

    /// Returns the active tab's surfaces, mutable.
    pub(crate) fn active_surfaces_mut(&mut self) -> impl Iterator<Item = &mut TerminalSurface> {
        self.active_tab_mut().into_iter().flat_map(|t| t.surfaces.iter_mut())
    }

    /// Returns the active tab's focused surface.
    pub(crate) fn focused_surface(&self) -> Option<&TerminalSurface> {
        let tab = self.active_tab()?;
        tab.surfaces.get(tab.focused)
    }

    /// Returns the active tab's hovered surface.
    pub(crate) fn hovered_surface(&self) -> Option<&TerminalSurface> {
        let tab = self.active_tab()?;
        tab.surfaces.get(tab.hovered)
    }

    /// Returns the active tab's focused surface, mutable.
    pub(crate) fn focused_surface_mut(&mut self) -> Option<&mut TerminalSurface> {
        let tab = self.active_tab_mut()?;
        tab.surfaces.get_mut(tab.focused)
    }

    /// Returns the active tab's hovered surface, mutable.
    pub(crate) fn hovered_surface_mut(&mut self) -> Option<&mut TerminalSurface> {
        let tab = self.active_tab_mut()?;
        tab.surfaces.get_mut(tab.hovered)
    }

    /// Returns the active tab's modifiers.
    pub(crate) fn modifiers(&self) -> winit::keyboard::ModifiersState {
        self.hovered_surface().map(|s| s.input.modifiers).unwrap_or_default()
    }

    /// Returns the active tab's title, or the default.
    pub(crate) fn active_title(&self) -> &str {
        self.tabs
            .get(self.active_idx)
            .and_then(|t| t.surfaces.get(t.focused))
            .map(|s| s.title.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or("Jetfish")
    }

    /// Returns each tab's focused-pane title.
    pub(crate) fn tab_titles(&self) -> Vec<&str> {
        self.tabs
            .iter()
            .map(|t| t.surfaces.get(t.focused).map(|s| s.title.as_str()).unwrap_or_default())
            .collect()
    }

    /// Switches the active tab by a signed delta, wrapping.
    pub(crate) fn switch_tab(&mut self, delta: i32) {
        let n = self.tabs.len();
        if n == 0 {
            return;
        }
        self.active_idx = wrap_add(self.active_idx, delta, n);
        self.activate_tab();
    }

    /// Switches to a tab by index, no-op when out of range.
    pub(crate) fn switch_to_tab(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.active_idx = i;
            self.activate_tab();
        }
    }

    /// Removes the active tab.
    ///
    /// Returns `true` if no tabs remain.
    pub(crate) fn close_tab(&mut self) -> bool {
        if self.tabs.is_empty() {
            return true;
        }
        self.tabs.remove(self.active_idx);
        self.active_idx = self.active_idx.min(self.tabs.len().saturating_sub(1));
        let empty = self.tabs.is_empty();
        if !empty {
            self.activate_tab();
        }
        empty
    }

    /// Updates focus flags, forces a render mark, and clears stale resize
    /// coalescing.
    pub(crate) fn activate_tab(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.update_focus_flags();
        for s in &mut tab.surfaces {
            s.state.needs_render = true;
            s.resize.pending = None;
        }
    }

    /// Resizes the active tab's surfaces to their rects.
    pub(crate) fn relayout_active(&mut self, win_rect: Vec4) {
        if let Some(tab) = self.active_tab_mut() {
            tab.relayout(win_rect);
        }
    }

    /// Resizes every tab's surfaces to their rects.
    pub(crate) fn relayout_all(&mut self, win_rect: Vec4) {
        for tab in &mut self.tabs {
            tab.relayout(win_rect);
        }
    }

    /// Routes a wheel event to the scroll-owner surface, or the hovered one.
    pub(crate) fn route_scroll(&mut self, ev: &winit::event::WindowEvent) {
        let owner = self.scroll_owner;
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        if let Some(owner) = owner
            && let Some(s) = tab.surfaces.iter_mut().find(|s| s.id == owner)
        {
            s.handle_scroll(ev);
            return;
        }
        if let Some(s) = tab.surfaces.get_mut(tab.hovered) {
            s.handle_scroll(ev);
        }
    }

    /// Routes a wheel event with touch phases.
    pub(crate) fn route_wheel(&mut self, ev: &winit::event::WindowEvent) {
        let winit::event::WindowEvent::MouseWheel { delta, phase, .. } = ev else {
            return;
        };
        let Some(target) =
            self.active_tab().and_then(|tab| tab.surfaces.get(tab.hovered).map(|s| s.id))
        else {
            return;
        };
        match phase {
            winit::event::TouchPhase::Started => {
                self.scroll_owner = Some(target);
                self.route_scroll(ev);
            }
            winit::event::TouchPhase::Moved => {
                if matches!(delta, winit::event::MouseScrollDelta::PixelDelta(_))
                    && self.scroll_owner.is_none()
                {
                    self.scroll_owner = Some(target);
                }
                self.route_scroll(ev);
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                self.scroll_owner = None;
            }
        }
    }

    /// Polls every surface's engine.
    ///
    /// Returns `(any_pending, needs_redraw)`.
    pub(crate) fn poll_all(&mut self) -> (bool, bool) {
        let mut any_pending = false;
        let mut needs_redraw = false;
        for s in self.tabs.iter_mut().flat_map(|t| t.surfaces.iter_mut()) {
            let gen_before = s.engine.layout_generation();
            let polled = match s.engine.poll() {
                Ok(p) => p,
                Err(e) => {
                    log::error!("poll failed: {e}");
                    false
                }
            };
            let gen_advanced = s.engine.layout_generation() != gen_before;
            if gen_advanced {
                s.resize.pending = None;
            }
            needs_redraw |= gen_advanced;
            any_pending |= polled;
        }
        (any_pending, needs_redraw)
    }

    /// Cycles the focused split by a signed delta, wrapping.
    pub(crate) fn focus_split(&mut self, delta: i32) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let n = tab.surfaces.len();
        if n == 0 {
            return;
        }
        tab.hovered = wrap_add(tab.hovered, delta, n);
        tab.focused = tab.hovered;
        tab.update_focus_flags();
    }

    /// Routes scroll/scrollbar to the surface under `pos`, hover-to-focus.
    pub(crate) fn hover_at(&mut self, pos: Vec2, win_rect: Vec4) {
        self.cursor_pos = Some(pos);
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.hover_at(pos, win_rect);
    }

    /// Makes the surface under the last known cursor the split base.
    pub(crate) fn focus_clicked(&mut self, win_rect: Vec4) {
        let Some(c) = self.cursor_pos else {
            return;
        };
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.focus_clicked(c, win_rect);
    }

    /// Removes the focused surface.
    ///
    /// Returns `true` if no tabs remain.
    pub(crate) fn close_surface(&mut self, win_rect: Vec4) -> bool {
        let Some(tab) = self.active_tab_mut() else {
            return true;
        };
        if tab.close_active() {
            return self.close_tab();
        }
        self.relayout_active(win_rect);
        false
    }

    /// Blurs every surface.
    pub(crate) fn blur_all(&mut self) {
        for tab in &mut self.tabs {
            tab.blur_all();
        }
    }

    /// Re-activates the active pane.
    pub(crate) fn reactivate(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.update_focus_flags();
    }

    /// Scrolls the hovered surface's scrollbar to `target` px from the bottom.
    pub(crate) fn scroll_active_to(&mut self, target: f32) {
        let Some(s) = self.hovered_surface_mut() else {
            return;
        };
        s.scroll_to(target);
    }

    /// Returns the surface owning the current mouse interaction.
    pub(crate) fn mouse_surface_mut(&mut self) -> Option<&mut TerminalSurface> {
        let tab = self.active_tab_mut()?;
        if let Some(i) = tab.surfaces.iter().position(|s| s.scroll.drag) {
            return tab.surfaces.get_mut(i);
        }
        tab.surfaces.get_mut(tab.hovered)
    }

    /// Propagates a modifier change to every surface of the active tab.
    pub(crate) fn set_modifiers(&mut self, state: winit::keyboard::ModifiersState) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        for s in &mut tab.surfaces {
            s.input.modifiers = state;
        }
    }
}

/// Wraps `idx + delta` into `[0, len)`.
const fn wrap_add(idx: usize, delta: i32, len: usize) -> usize {
    (idx as isize + delta as isize).rem_euclid(len as isize) as usize
}
