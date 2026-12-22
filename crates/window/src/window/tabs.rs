// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Tab and split management.

use super::*;

impl Window {
    /// Initializes a surface's GPU resources.
    pub(crate) fn init_surface_gpu(&self, surface: &mut TerminalSurface) {
        let renderer = &self.renderer;
        surface.probe_layout(&renderer.config);
        surface.init_render(renderer.window.clone(), &self.renderer.gpu);
    }

    pub(crate) fn add_tab(&mut self, mut surface: TerminalSurface) {
        self.init_surface_gpu(&mut surface);
        surface.rect = Vec4::new(0.0, 0.0, 1.0, 1.0);
        self.shell.tabs.push(Tab::new(surface));
        self.shell.active_idx = self.shell.tabs.len().saturating_sub(1);
        // Size the new tab's grid from the current window size.
        self.shell.relayout_active(self.rect());
        self.request_redraw();
    }

    pub(crate) fn switch_tab(&mut self, delta: i32) {
        self.shell.switch_tab(delta);
        self.after_switch();
    }

    pub(crate) fn switch_to_tab(&mut self, i: usize) {
        self.shell.switch_to_tab(i);
        self.after_switch();
    }

    /// Refreshes the titlebar and redraws after a tab switch.
    pub(crate) fn after_switch(&mut self) {
        self.sync_title();
        self.request_redraw();
    }

    /// Refreshes the titlebar title and proxy icon from the active
    /// tab's focused surface.
    pub(crate) fn sync_title(&self) {
        let w = &self.renderer.window;
        w.set_title(self.shell.active_title());
        let Some(cwd) = self.shell.focused_surface().and_then(|s| s.cwd.as_deref()) else {
            return;
        };
        crate::platform::set_represented_url(&**w, cwd);
    }

    /// Removes the active tab.
    ///
    /// Returns `true` if no tabs remain.
    pub(crate) fn close_tab(&mut self) -> bool {
        let empty = self.shell.close_tab();
        if !empty {
            self.after_switch();
        }
        empty
    }

    pub(crate) fn add_split(
        &mut self,
        dir: SplitDirection,
        before: bool,
        mut surface: TerminalSurface,
    ) {
        self.init_surface_gpu(&mut surface);
        if let Some(tab) = self.shell.active_tab_mut() {
            tab.split(dir, before, surface);
        }
        self.shell.relayout_active(self.rect());
        self.request_redraw();
    }

    pub(crate) fn relayout_active(&mut self) {
        self.shell.relayout_active(self.rect());
    }

    pub(crate) fn focus_split(&mut self, delta: i32) {
        self.shell.focus_split(delta);
        self.request_redraw();
    }

    /// Removes the focused surface.
    ///
    /// Returns `true` if the window has no tabs left.
    pub(crate) fn close_surface(&mut self) -> bool {
        // Sync the swapchain to the actual window size first.
        self.sync_surface_size();
        let closed = self.shell.close_surface(self.rect());
        self.sync_title();
        self.request_redraw();
        closed
    }
}
