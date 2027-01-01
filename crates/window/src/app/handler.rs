// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Winit [`winit::application::ApplicationHandler`] implementation.

use std::time::Instant;

use jetfish_text::Raster;

use super::{App, WindowAction};
use crate::window::{BLINK_INTERVAL, FRAME_WAKE, IDLE_WAKE, SplitDirection};

impl winit::application::ApplicationHandler for App {
    /// Called when the event loop is woken up via `EventLoopProxy::wake_up`,
    /// merging the PTY wake and single-instance IPC paths.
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

        // PTY reader signalled: re-layout and redraw when a poll advances the
        // layout generation.
        for w in &mut self.windows {
            let (_, needs_redraw) = w.poll_all();
            // Re-queue the redraw instead of rendering synchronously.
            if needs_redraw {
                w.request_redraw();
            }
        }
    }

    /// Called before surfaces can be created, the desktop-platform startup
    /// signal.
    fn can_create_surfaces(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) {
        if self.windows.is_empty()
            && let Err(e) = self.new_window(el, None)
        {
            *jetfish_globals::lock(&self.startup_error) = Some(e);
            el.exit();
        }
    }

    /// Runs the idle maintenance: menus, blink, poll, raster, menu events, and
    /// the control-flow deadline.
    fn about_to_wait(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) {
        self.install_menus();
        self.update_blink();

        // Mid-frame, request a redraw each short tick so the settle debounce
        // fires promptly.
        let any_frame = self.surfaces().any(|s| s.engine.framed_output_active());
        if any_frame && self.last_frame_tick.finished(FRAME_WAKE) {
            self.last_frame_tick.restart();
            self.request_redraw_all();
        }

        // Poll and rasterize; the flags feed the idle control-flow below.
        let (any_pending, any_timer) = self.poll_windows();
        self.rasterize();
        if self.close_exited(el) {
            return;
        }
        match crate::menu::poll_menu_events() {
            crate::menu::MenuAction::NewWindow => self.spawn_or_report(el),
            crate::menu::MenuAction::SwitchTab { window, tab }
                if let Some(w) = self.windows.get_mut(window) =>
            {
                w.switch_to_tab(tab);
                // Unminimize, then bring the owning window to the front.
                w.renderer.window.set_minimized(false);
                w.renderer.window.focus_window();
                self.focused_window = window;
            }
            crate::menu::MenuAction::NewTab => {
                if let Some(i) = self.focused_idx() {
                    if let Some(surface) = self.make_surface_or_report()
                        && let Some(w) = self.windows.get_mut(i)
                    {
                        w.add_tab(surface);
                        // Unminimize, then bring the window to front.
                        w.renderer.window.set_minimized(false);
                        w.renderer.window.focus_window();
                    }
                } else {
                    self.spawn_or_report(el);
                }
            }
            crate::menu::MenuAction::SplitRight if let Some(i) = self.focused_idx_or_spawn(el) => {
                self.split_surface(i, SplitDirection::Horizontal, false);
            }
            crate::menu::MenuAction::SplitLeft if let Some(i) = self.focused_idx_or_spawn(el) => {
                self.split_surface(i, SplitDirection::Horizontal, true);
            }
            crate::menu::MenuAction::SplitDown if let Some(i) = self.focused_idx_or_spawn(el) => {
                self.split_surface(i, SplitDirection::Vertical, false);
            }
            crate::menu::MenuAction::SplitUp if let Some(i) = self.focused_idx_or_spawn(el) => {
                self.split_surface(i, SplitDirection::Vertical, true);
            }
            crate::menu::MenuAction::CloseSurface
                if let Some(i) = self.focused_idx()
                    && self.windows.get_mut(i).is_some_and(|w| w.close_surface()) =>
            {
                self.remove_window(i);
                self.exit_if_empty(el);
            }
            crate::menu::MenuAction::CloseTab
                if let Some(i) = self.focused_idx()
                    && self.windows.get_mut(i).is_some_and(|w| w.close_tab()) =>
            {
                self.remove_window(i);
                self.exit_if_empty(el);
            }
            crate::menu::MenuAction::CloseWindow if let Some(i) = self.focused_idx() => {
                self.remove_window(i);
                self.exit_if_empty(el);
            }
            crate::menu::MenuAction::CloseAllWindows => {
                self.windows.clear();
                self.exit_if_empty(el);
            }
            crate::menu::MenuAction::Copy if let Some(i) = self.focused_idx() => {
                if let Some(w) = self.windows.get_mut(i) {
                    w.copy_selection(&mut self.clipboard);
                }
            }
            crate::menu::MenuAction::Paste if let Some(i) = self.focused_idx() => {
                if let Some(w) = self.windows.get_mut(i) {
                    w.paste(&mut self.clipboard);
                }
            }
            crate::menu::MenuAction::ZoomIn if let Some(w) = self.focused_window_mut() => {
                w.zoom_font(1.0);
            }
            crate::menu::MenuAction::ZoomOut if let Some(w) = self.focused_window_mut() => {
                w.zoom_font(-1.0);
            }
            crate::menu::MenuAction::ZoomReset if let Some(w) = self.focused_window_mut() => {
                w.zoom_font(0.0);
            }
            crate::menu::MenuAction::Quit => el.exit(),
            _ => {}
        }
        // Event-driven idle: sleep until an event or a timer fires.
        let control_flow = if self.windows.is_empty() {
            winit::event_loop::ControlFlow::Wait
        } else if any_frame {
            winit::event_loop::ControlFlow::WaitUntil(Instant::now() + FRAME_WAKE)
        } else if any_pending {
            // PTY data is flowing: busy-poll so the parser keeps pace with the reader.
            winit::event_loop::ControlFlow::Poll
        } else if Raster::shared().pending() || any_timer {
            winit::event_loop::ControlFlow::WaitUntil(Instant::now() + IDLE_WAKE)
        } else if let Some(deadline) = self.next_blink_deadline() {
            winit::event_loop::ControlFlow::WaitUntil(deadline)
        } else {
            winit::event_loop::ControlFlow::Wait
        };
        el.set_control_flow(control_flow);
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
        // Focus only changes on an OS focus event; hover/click switches within
        // the window.
        if matches!(&ev, winit::event::WindowEvent::Focused(true)) {
            self.focused_window = idx;
        }
        // Refresh the IME cursor area before any keyboard input.
        if matches!(
            &ev,
            winit::event::WindowEvent::KeyboardInput {
                event: winit::event::KeyEvent { state: winit::event::ElementState::Pressed, .. },
                ..
            }
        ) {
            if let Some(w) = self.windows.get_mut(idx) {
                w.position_ime();
            }
            // Typing restarts the cursor-blink timer, so it blinks only when
            // idle.
            self.last_blink_tick.restart();
        }
        let Some(action) = self.windows.get(idx).map(|w| w.classify(&ev)) else {
            return;
        };
        match action {
            WindowAction::CloseWindow => {
                self.remove_window(idx);
                self.exit_if_empty(el);
            }
            WindowAction::CloseSurface
                if self.windows.get_mut(idx).is_some_and(|w| w.close_surface()) =>
            {
                self.remove_window(idx);
                self.exit_if_empty(el);
            }
            WindowAction::CloseTab if self.windows.get_mut(idx).is_some_and(|w| w.close_tab()) => {
                self.remove_window(idx);
                self.exit_if_empty(el);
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
                if let Some(w) = self.windows.get_mut(idx) {
                    w.add_tab(surface);
                }
            }
            WindowAction::SplitRight => self.split_surface(idx, SplitDirection::Horizontal, false),
            WindowAction::SplitLeft => self.split_surface(idx, SplitDirection::Horizontal, true),
            WindowAction::SplitDown => self.split_surface(idx, SplitDirection::Vertical, false),
            WindowAction::SplitUp => self.split_surface(idx, SplitDirection::Vertical, true),
            WindowAction::NextSplit if let Some(w) = self.windows.get_mut(idx) => w.focus_split(1),
            WindowAction::PrevSplit if let Some(w) = self.windows.get_mut(idx) => w.focus_split(-1),
            WindowAction::NextTab if let Some(w) = self.windows.get_mut(idx) => w.switch_tab(1),
            WindowAction::PrevTab if let Some(w) = self.windows.get_mut(idx) => w.switch_tab(-1),
            WindowAction::SwitchTab(i) if let Some(w) = self.windows.get_mut(idx) => {
                w.switch_to_tab(i);
            }
            WindowAction::Paste if let Some(w) = self.windows.get_mut(idx) => {
                w.paste(&mut self.clipboard);
            }
            WindowAction::ImeCommit(text) if let Some(w) = self.windows.get_mut(idx) => {
                w.ime_commit(&text);
                w.position_ime();
            }
            WindowAction::ImePosition if let Some(w) = self.windows.get_mut(idx) => {
                w.position_ime();
            }
            WindowAction::Copy if let Some(w) = self.windows.get_mut(idx) => {
                w.copy_selection(&mut self.clipboard);
            }
            WindowAction::ZoomIn if let Some(w) = self.windows.get_mut(idx) => w.zoom_font(1.0),
            WindowAction::ZoomOut if let Some(w) = self.windows.get_mut(idx) => w.zoom_font(-1.0),
            WindowAction::ZoomReset if let Some(w) = self.windows.get_mut(idx) => w.zoom_font(0.0),
            WindowAction::ScrollToPrompt if let Some(w) = self.windows.get_mut(idx) => {
                w.scroll_active_to(0.0);
            }
            WindowAction::ScrollToTop if let Some(w) = self.windows.get_mut(idx) => {
                w.scroll_active_to(f32::MAX);
            }
            WindowAction::CopyCommandOutput if let Some(w) = self.windows.get_mut(idx) => {
                w.copy_command_output(&mut self.clipboard);
            }
            WindowAction::None if let Some(w) = self.windows.get_mut(idx) => {
                w.handle_event(ev, &mut self.clipboard);
            }
            _ => {}
        }
    }
}

impl App {
    /// Returns the next blink deadline, or `None` when nothing blinks.
    fn next_blink_deadline(&self) -> Option<Instant> {
        let cursor = self.surfaces().any(|s| s.engine.cursor_blink());
        let text = self.surfaces().any(|s| s.engine.has_blink());
        let cursor_dl = cursor.then(|| self.last_blink_tick.as_instant() + BLINK_INTERVAL);
        let text_dl = text.then(|| self.last_text_blink_tick.as_instant() + BLINK_INTERVAL);
        cursor_dl.into_iter().chain(text_dl).min()
    }
}
