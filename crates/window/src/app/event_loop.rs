// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Event-loop support: menus, blink, poll cadence and raster.

use jetfish_globals::Phase;
use jetfish_text::Raster;

use super::*;
use crate::window::BLINK_INTERVAL;

impl App {
    /// Installs the menu bar and Dock menu on first idle, and rebuilds the
    /// Dock menu when the tab list or a title changes.
    pub(crate) fn install_menus(&mut self) {
        // Installed on the first idle so its ~18 ms AppKit setup stays off the
        // launch path; `None` on non-macOS.
        if self.menu.is_none() {
            self.menu = crate::menu::install_menu();
        }
        // Rebuild when the tab list or a title changes.
        let tabs = self.dock_tabs();
        if self.dock_menu.is_none() {
            self.dock_menu = crate::menu::install_dock_menu(&tabs);
            self.dock_tabs = tabs;
        } else if tabs != self.dock_tabs {
            self.dock_menu = crate::menu::rebuild_dock_menu(&tabs);
            self.dock_tabs = tabs;
        }
    }

    /// Flips the cursor and text blink phases every ~500ms when any surface
    /// requests them.
    pub(crate) fn update_blink(&mut self) {
        // Cursor blink, `DEC 12`: flip the phase every ~500ms.
        let any_blink = self.surfaces().any(|s| s.engine.cursor_blink());
        if any_blink && self.last_blink_tick.finished(BLINK_INTERVAL) {
            self.last_blink_tick.restart();
            // Flip the shared phase once; per-surface flips would cancel out.
            Phase::toggle_cursor_blink();
            let needs = self
                .windows
                .iter_mut()
                .flat_map(|w| w.shell.tabs.iter_mut())
                .flat_map(|t| t.surfaces.iter_mut())
                .fold(false, |needs, s| needs | s.engine.toggle_cursor_blink());
            if needs {
                self.request_redraw_all();
            }
        }

        // `SGR 5` text blink: flip the phase every ~500ms.
        let any_text_blink = self.surfaces().any(|s| s.engine.has_blink());
        if any_text_blink && self.last_text_blink_tick.finished(BLINK_INTERVAL) {
            self.last_text_blink_tick.restart();
            for w in &mut self.windows {
                let needs = w
                    .shell
                    .tabs
                    .iter_mut()
                    .flat_map(|t| t.surfaces.iter_mut())
                    .fold(false, |needs, s| needs | s.engine.toggle_blink());
                if needs {
                    w.request_redraw();
                }
            }
        }
    }

    /// Polls every surface's engine, re-requests redraws, recovers stalled
    /// redraws, and settles the resize debounce.
    ///
    /// Returns `(any_pending, any_timer)`.
    pub(crate) fn poll_windows(&mut self) -> (bool, bool) {
        let mut any_pending = false;
        let mut any_timer = false;
        // Poll on the idle wake so the debounce fires without a spin; request
        // a redraw when a poll bumps the layout generation.
        for w in &mut self.windows {
            let (polled, needs_redraw) = w.poll_all();
            any_pending |= polled;
            // Re-request while the GPU has pending work.
            let gpu_pending = w
                .shell
                .tabs
                .iter()
                .flat_map(|t| &t.surfaces)
                .any(|s| !s.engine.framed_output_active() && s.state.needs_render);
            if needs_redraw || gpu_pending {
                w.request_redraw();
            }
            // Force a present when the Wayland frame callback was dropped.
            w.recover_stalled_redraw(jetfish_gpu::config::REDRAW_STALL, &mut self.clipboard);
            // Resize coalescing timed out: present the reflowed frame. Skip the
            // ALT screen, whose `?2026l` frame end always arrives.
            let mut flush_resize = false;
            for s in w.shell.tabs.iter_mut().flat_map(|t| t.surfaces.iter_mut()) {
                if !s.engine.is_alt()
                    && s.resize
                        .pending
                        .is_some_and(|ts| ts.elapsed() >= jetfish_gpu::config::RESIZE_COALESCE)
                {
                    s.resize.pending = None;
                    flush_resize = true;
                }
            }
            if flush_resize {
                w.request_redraw();
            }
            // Resume the cursor blink once the resize settles.
            if w.shell
                .tabs
                .iter()
                .flat_map(|t| &t.surfaces)
                .any(|s| s.resize.last.finished(jetfish_gpu::config::RESIZE_SCROLL_DEBOUNCE))
            {
                Phase::set_resizing(false);
            }
            // Turn off `presentWithTransaction` once the `Resized` stream is
            // quiet.
            if w.resizing
                && w.resize_at.is_some_and(|t| t.elapsed() >= crate::platform::RESIZE_QUIET)
            {
                w.resize_at = None;
                w.set_resizing(false);
            }
            // Keep a poll wake while a redraw, coalesce, or resize-quiet
            // timeout is pending.
            any_timer |= w.redraw_queued.get()
                || w.resizing
                || w.shell
                    .tabs
                    .iter()
                    .flat_map(|t| &t.surfaces)
                    .any(|s| s.resize.pending.is_some());
        }
        (any_pending, any_timer)
    }

    /// Rasterizes every surface's queued glyphs, then runs the LRU maintain.
    pub(crate) fn rasterize(&mut self) {
        // Drop each surface's cached atlas clones before the drain, which needs
        // unique ownership.
        if Raster::shared().pending() {
            for s in self
                .windows
                .iter_mut()
                .flat_map(|w| w.shell.tabs.iter_mut())
                .flat_map(|t| t.surfaces.iter_mut())
            {
                s.cache.cached_atlas = Vec::new();
            }
        }
        if Raster::shared().drain(1).unwrap_or(false) {
            self.request_redraw_all();
        }
    }

    /// Closes any terminal whose shell exited.
    ///
    /// Returns `true` when the app should quit.
    pub(crate) fn close_exited(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) -> bool {
        for i in (0..self.windows.len()).rev() {
            if self.windows[i].close_exited() {
                self.remove_window(i);
            }
        }
        self.exit_if_empty(el)
    }
}
