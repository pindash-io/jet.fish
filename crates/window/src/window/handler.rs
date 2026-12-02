// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The winit [`ApplicationHandler`] implementation.

use std::time::{Duration, Instant};

use jetfish_globals::Phase;
use jetfish_text::Raster;

use super::app::WindowAction;
use super::{App, SplitDirection};
use super::{FRAME_WAKE, IDLE_WAKE};

impl winit::application::ApplicationHandler for App {
    /// Called when the event loop is woken up via `EventLoopProxy::wake_up`.
    /// Merges the PTY wake path and the single-instance IPC path (both use
    /// the proxy to cross the thread boundary).
    fn proxy_wake_up(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) {
        // Drain forwarded `new-window` requests first.
        if let Some(rx) = self.ipc_rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(req) => {
                        if let Err(e) = self.new_window(el, Some(req)) {
                            log::error!("failed to create window: {e}");
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        self.ipc_rx = Some(rx);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        break;
                    }
                }
            }
        }

        // PTY reader signalled: drain new bytes and, when the poll advances
        // the layout generation, re-layout + redraw this cycle.
        for w in &mut self.windows {
            let (_, needs_redraw) = w.poll_all();
            // Re-queue a redraw (coalesced) rather than rendering
            // synchronously: yazi's preview is a clear frame ~11 ms before
            // its draw frame, and rendering each wake flashes the blank
            // clear. `request_redraw` coalesces them.
            if needs_redraw {
                w.request_redraw();
            }
        }
    }

    /// Called before surfaces can be created. This is the desktop-platform
    /// startup signal (in winit 0.31 `resumed` is iOS/Android/Web-only), so
    /// the first window is created here.
    fn can_create_surfaces(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) {
        if self.windows.is_empty()
            && let Err(e) = self.new_window(el, None)
        {
            *self.startup_error.lock().unwrap() = Some(e);
            el.exit();
        }
    }

    /// Sleep while idle, but wake every `IDLE_WAKE` so live-resize events are
    /// still processed promptly (macOS delivers them outside the normal event
    /// path). Also polls the menu event channel (File → New Window).
    fn about_to_wait(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) {
        // Deferred: install the menu on the first idle: after the first
        // frame renders, so its ~18ms AppKit setup is off the launch
        // critical path. `install_menu` returns `None` on non-macOS.
        if self.menu.is_none() {
            self.menu = crate::menu::install_menu();
        }
        // The Dock menu lists every tab (across every window) with its
        // focused pane's title, so rebuild whenever the list or a title
        // changes.
        let tabs = self.dock_tabs();
        if self.dock_menu.is_none() {
            self.dock_menu = crate::menu::install_dock_menu(&tabs);
            self.dock_tabs = tabs;
        } else if tabs != self.dock_tabs {
            self.dock_menu = crate::menu::rebuild_dock_menu(&tabs);
            self.dock_tabs = tabs;
        }
        // Cursor blink (DEC 12): flip the cursor phase every ~500ms while any
        // surface's cursor blinks, so the next redraw toggles its visibility.
        let any_blink = self.surfaces().any(|s| s.engine.cursor_blink());
        if any_blink && self.last_blink_tick.finished(Duration::from_millis(500)) {
            self.last_blink_tick.restart();
            // Flip the shared phase once: flipping it per surface would
            // toggle it N times (cancelling out with multiple tabs/panes),
            // which is why a fresh tab's cursor stopped blinking.
            Phase::toggle_cursor_blink();
            let mut needs = false;
            for w in &mut self.windows {
                for t in &mut w.tabs {
                    for s in &mut t.surfaces {
                        needs |= s.engine.toggle_cursor_blink();
                    }
                }
            }
            if needs {
                self.request_redraw_all();
            }
        }

        // SGR 5 text blink: flip the phase every ~500ms when any surface has
        // blinking text. `toggle_blink` bumps the engine's layout generation,
        // so the next redraw re-renders the blinking spans (fg ↔ bg).
        let any_text_blink = self.surfaces().any(|s| s.engine.has_blink());
        if any_text_blink
            && self
                .last_text_blink_tick
                .finished(Duration::from_millis(500))
        {
            self.last_text_blink_tick.restart();
            for w in &mut self.windows {
                let mut needs = false;
                for t in &mut w.tabs {
                    for s in &mut t.surfaces {
                        needs |= s.engine.toggle_blink();
                    }
                }
                if needs {
                    w.request_redraw();
                }
            }
        }

        // While a surface is mid-frame, request a redraw each short tick so
        // the engine's settle debounce fires promptly after the frame ends.
        // The implicit alt frame settles at ~4ms; `WaitUntil` wakes the loop
        // at that cadence (16ms otherwise).
        let any_frame = self.surfaces().any(|s| s.engine.framed_output_active());
        let frame_wake = if any_frame { FRAME_WAKE } else { IDLE_WAKE };
        if any_frame && self.last_frame_tick.finished(frame_wake) {
            self.last_frame_tick.restart();
            self.request_redraw_all();
        }

        // Poll every surface's engine on the idle wake so the 50ms debounce
        // fires without a redraw-driven keep-alive spin. When a poll bumps the
        // layout generation, request a redraw so `redraw_layout` re-shapes.
        for w in &mut self.windows {
            let (_, needs_redraw) = w.poll_all();
            // A coalesced redraw can outlive `resize_pending` (cleared by
            // `poll_all`), and then nothing advances the layout generation to
            // re-request it, so the window freezes on the stale frame. Re-request
            // while the GPU has pending work too.
            let gpu_pending = w
                .tabs
                .iter()
                .flat_map(|t| &t.surfaces)
                .any(|s| s.state.as_ref().is_some_and(|st| st.needs_render));
            if needs_redraw || gpu_pending {
                w.request_redraw();
            }
            // A redraw pending past the stall threshold means the Wayland
            // frame callback was dropped (e.g. the window moved across
            // workspaces); force a present to re-request it and unblock.
            w.recover_stalled_redraw(jetfish_gpu::config::REDRAW_STALL, &mut self.clipboard);
            // Resize coalescing timed out (no shell redraw arrived): present
            // the reflowed frame anyway. Skip the ALT screen: its frame end
            // is the `?2026l` (nvim's `tui_flush`), which always arrives, so
            // the 50ms timeout would race it and present a half-drawn frame
            // (the jitter).
            let mut flush_resize = false;
            for t in &mut w.tabs {
                for s in &mut t.surfaces {
                    if !s.engine.is_alt()
                        && s.resize_pending
                            .is_some_and(|ts| ts.elapsed() >= jetfish_gpu::config::RESIZE_COALESCE)
                    {
                        s.resize_pending = None;
                        flush_resize = true;
                    }
                }
            }
            if flush_resize {
                w.request_redraw();
            }
            // Resume the cursor blink once the resize settles (the same
            // debounce that suppresses scroll momentum). The next redraw
            // re-lays out with the resumed blink phase.
            if w.tabs.iter().flat_map(|t| &t.surfaces).any(|s| {
                s.last_resize
                    .finished(jetfish_gpu::config::RESIZE_SCROLL_DEBOUNCE)
            }) {
                Phase::set_resizing(false);
            }
            // Turn the macOS `presentWithTransaction` flag off once the
            // `Resized` stream has been quiet (no-op off macOS).
            if w.resize.settle(crate::platform::RESIZE_QUIET) {
                w.set_resizing(false);
            }
        }

        // Rasterize every surface's queued glyphs and run the LRU maintain once.
        // The drain needs unique ownership of the atlas pages, so drop each
        // surface's cached `Arc<Pixmap>` clones first (a surface that skipped
        // layout still holds them), but only when the queue is non-empty.
        if Raster::shared().pending().unwrap_or(false) {
            for w in &mut self.windows {
                for t in &mut w.tabs {
                    for s in &mut t.surfaces {
                        s.cached_atlas = Vec::new();
                    }
                }
            }
        }
        if Raster::shared().drain().unwrap_or(false) {
            self.request_redraw_all();
        }

        // Close any terminal whose shell exited (typed `exit` / Ctrl-D).
        for i in (0..self.windows.len()).rev() {
            let empty = self.windows[i].close_exited();
            if empty {
                self.remove_window(i);
            }
        }
        if self.exit_if_empty(el) {
            return;
        }
        match crate::menu::poll_menu_events() {
            crate::menu::MenuAction::NewWindow => self.spawn_or_report(el),
            crate::menu::MenuAction::SwitchTab { window, tab } => {
                if let Some(w) = self.windows.get_mut(window) {
                    w.switch_to_tab(tab);
                    // Bring the owning window to the front so the tab the
                    // user picked is actually visible.
                    if let Some(win) = w.window.clone() {
                        win.focus_window();
                    }
                    self.focused_window = window;
                }
            }
            crate::menu::MenuAction::NewTab => {
                if let Some(i) = self.focused_idx() {
                    if let Some(surface) = self.make_surface_or_report() {
                        self.windows[i].add_tab(&self.gpu, surface);
                        // Bring the window to front (Dock menu / menu bar).
                        if let Some(win) = self.windows[i].window.clone() {
                            win.focus_window();
                        }
                    }
                } else {
                    self.spawn_or_report(el);
                }
            }
            crate::menu::MenuAction::SplitRight => {
                if let Some(i) = self.focused_idx_or_spawn(el) {
                    self.split_surface(i, SplitDirection::Horizontal, false);
                }
            }
            crate::menu::MenuAction::SplitLeft => {
                if let Some(i) = self.focused_idx_or_spawn(el) {
                    self.split_surface(i, SplitDirection::Horizontal, true);
                }
            }
            crate::menu::MenuAction::SplitDown => {
                if let Some(i) = self.focused_idx_or_spawn(el) {
                    self.split_surface(i, SplitDirection::Vertical, false);
                }
            }
            crate::menu::MenuAction::SplitUp => {
                if let Some(i) = self.focused_idx_or_spawn(el) {
                    self.split_surface(i, SplitDirection::Vertical, true);
                }
            }
            crate::menu::MenuAction::CloseSurface => {
                if let Some(i) = self.focused_idx()
                    && self.windows[i].close_surface()
                {
                    self.remove_window(i);
                    self.exit_if_empty(el);
                }
            }
            crate::menu::MenuAction::CloseTab => {
                if let Some(i) = self.focused_idx()
                    && self.windows[i].close_tab()
                {
                    self.remove_window(i);
                    self.exit_if_empty(el);
                }
            }
            crate::menu::MenuAction::CloseWindow => {
                if let Some(i) = self.focused_idx() {
                    self.remove_window(i);
                    self.exit_if_empty(el);
                }
            }
            crate::menu::MenuAction::CloseAllWindows => {
                self.windows.clear();
                self.exit_if_empty(el);
            }
            crate::menu::MenuAction::Copy => {
                if let Some(i) = self.focused_idx() {
                    self.windows[i].copy_selection(&mut self.clipboard);
                }
            }
            crate::menu::MenuAction::Paste => {
                if let Some(i) = self.focused_idx() {
                    self.windows[i].paste(&mut self.clipboard);
                }
            }
            crate::menu::MenuAction::ZoomIn => {
                if let Some(i) = self.focused_idx() {
                    self.windows[i].zoom_font(1.0);
                }
            }
            crate::menu::MenuAction::ZoomOut => {
                if let Some(i) = self.focused_idx() {
                    self.windows[i].zoom_font(-1.0);
                }
            }
            crate::menu::MenuAction::ZoomReset => {
                if let Some(i) = self.focused_idx() {
                    self.windows[i].zoom_font(0.0);
                }
            }
            crate::menu::MenuAction::Quit => el.exit(),
            crate::menu::MenuAction::None => {}
        }
        // Idle keeps a short poll timer: the PTY reader's `UserEvent::Wake` can be
        // missed after a burst (the macOS run loop sleeps past it) and the preview
        // lags. Polling every `IDLE_WAKE` is cheap, and a frame shortens the tick
        // to `FRAME_WAKE` so the implicit settle fires between resizes.
        if self.windows.is_empty() {
            el.set_control_flow(winit::event_loop::ControlFlow::Wait);
        } else {
            el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                Instant::now() + frame_wake,
            ));
        }
    }

    fn window_event(
        &mut self,
        el: &dyn winit::event_loop::ActiveEventLoop,
        window_id: winit::window::WindowId,
        ev: winit::event::WindowEvent,
    ) {
        let Some(idx) = self.windows.iter().position(|w| w.id == window_id) else {
            return;
        };
        // The focused window only changes on an actual OS focus event.
        // Mouse hover/click only switches the view within the window.
        if matches!(&ev, winit::event::WindowEvent::Focused(true)) {
            self.focused_window = idx;
        }
        // Keep the IME/emoji-picker cursor area fresh on every key press:
        // macOS's Ctrl+Cmd+Space emoji picker is positioned from the last
        // set_ime_cursor_area call, so refresh it before any keyboard input.
        if matches!(
            &ev,
            winit::event::WindowEvent::KeyboardInput {
                event: winit::event::KeyEvent {
                    state: winit::event::ElementState::Pressed,
                    ..
                },
                ..
            }
        ) {
            self.windows[idx].position_ime();
            // Typing restarts the cursor-blink timer, so the cursor stays
            // visible while the user types (it blinks only when idle).
            self.last_blink_tick.restart();
        }
        match self.windows[idx].classify(&ev) {
            WindowAction::CloseWindow => {
                self.remove_window(idx);
                self.exit_if_empty(el);
            }
            WindowAction::CloseSurface => {
                let is_empty = self.windows[idx].close_surface();
                if is_empty {
                    self.remove_window(idx);
                    self.exit_if_empty(el);
                }
            }
            WindowAction::CloseTab => {
                let is_empty = self.windows[idx].close_tab();
                if is_empty {
                    self.remove_window(idx);
                    self.exit_if_empty(el);
                }
            }
            WindowAction::CloseAllWindows => {
                self.windows.clear();
                self.exit_if_empty(el);
            }
            WindowAction::NewWindow => {
                self.spawn_or_report(el);
            }
            WindowAction::NewTab => {
                let Some(surface) = self.make_surface_or_report() else {
                    return;
                };
                self.windows[idx].add_tab(&self.gpu, surface);
            }
            WindowAction::SplitRight => {
                self.split_surface(idx, SplitDirection::Horizontal, false);
            }
            WindowAction::SplitLeft => {
                self.split_surface(idx, SplitDirection::Horizontal, true);
            }
            WindowAction::SplitDown => {
                self.split_surface(idx, SplitDirection::Vertical, false);
            }
            WindowAction::SplitUp => {
                self.split_surface(idx, SplitDirection::Vertical, true);
            }
            WindowAction::NextSplit => {
                self.windows[idx].focus_split(1);
            }
            WindowAction::PrevSplit => {
                self.windows[idx].focus_split(-1);
            }
            WindowAction::NextTab => {
                self.windows[idx].switch_tab(1);
            }
            WindowAction::PrevTab => {
                self.windows[idx].switch_tab(-1);
            }
            WindowAction::SwitchTab(i) => {
                self.windows[idx].switch_to_tab(i);
            }
            WindowAction::Paste => {
                self.windows[idx].paste(&mut self.clipboard);
            }
            WindowAction::ImeCommit(text) => {
                self.windows[idx].ime_commit(&text);
                self.windows[idx].position_ime();
            }
            WindowAction::ImePosition => {
                self.windows[idx].position_ime();
            }
            WindowAction::Copy => {
                self.windows[idx].copy_selection(&mut self.clipboard);
            }
            WindowAction::ZoomIn => {
                self.windows[idx].zoom_font(1.0);
            }
            WindowAction::ZoomOut => {
                self.windows[idx].zoom_font(-1.0);
            }
            WindowAction::ZoomReset => {
                self.windows[idx].zoom_font(0.0);
            }
            WindowAction::ScrollToPrompt => {
                self.windows[idx].scroll_active_to(0.0);
            }
            WindowAction::ScrollToTop => {
                self.windows[idx].scroll_active_to(f32::MAX);
            }
            WindowAction::CopyCommandOutput => {
                self.windows[idx].copy_command_output(&mut self.clipboard);
            }
            WindowAction::None => {
                self.windows[idx].handle_event(ev, &mut self.clipboard);
            }
        }
    }
}
