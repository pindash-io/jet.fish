// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Event classification and routing.

use super::*;

impl Window {
    pub(crate) fn classify(&self, ev: &winit::event::WindowEvent) -> WindowAction {
        match ev {
            winit::event::WindowEvent::CloseRequested => WindowAction::CloseWindow,
            winit::event::WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        logical_key: winit::keyboard::Key::Character(c),
                        physical_key,
                        state: winit::event::ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                let mods = self.shell.modifiers();
                use winit::keyboard::{KeyCode, PhysicalKey};
                // Bracket keys are matched by physical key: with Shift, `]`
                // becomes `}` on a US layout, which would break `Cmd+Shift`+[].
                match physical_key {
                    // Paste on `Cmd+V`, or on `Ctrl+Shift+V` off macOS.
                    PhysicalKey::Code(KeyCode::KeyV) if crate::platform::copy_paste_mods(mods) => {
                        WindowAction::Paste
                    }
                    // Output copy precedes Copy: `Cmd+Shift+C` also matches
                    // `Cmd+C`.
                    PhysicalKey::Code(k)
                        if *k == crate::platform::copy_output_key()
                            && crate::platform::copy_output_chord(mods) =>
                    {
                        WindowAction::CopyCommandOutput
                    }
                    // Copy on `Cmd+C`, or on `Ctrl+Shift+C` off macOS.
                    PhysicalKey::Code(KeyCode::KeyC) if crate::platform::copy_paste_mods(mods) => {
                        WindowAction::Copy
                    }
                    // Insert alternates: `Ctrl+Insert` copies, `Shift+Insert`
                    // pastes.
                    PhysicalKey::Code(KeyCode::Insert)
                        if mods.control_key() && !mods.shift_key() && !mods.meta_key() =>
                    {
                        WindowAction::Copy
                    }
                    PhysicalKey::Code(KeyCode::Insert)
                        if mods.shift_key() && !mods.control_key() && !mods.meta_key() =>
                    {
                        WindowAction::Paste
                    }
                    // Font zoom on `Cmd+=`, `Cmd+-` and `Cmd+0`.
                    PhysicalKey::Code(KeyCode::Equal) if mods.meta_key() => WindowAction::ZoomIn,
                    PhysicalKey::Code(KeyCode::Minus) if mods.meta_key() => WindowAction::ZoomOut,
                    PhysicalKey::Code(KeyCode::Digit0) if mods.meta_key() => {
                        WindowAction::ZoomReset
                    }
                    // Scroll to the prompt on `Cmd+↓` and to the scrollback top
                    // on `Cmd+↑`.
                    PhysicalKey::Code(KeyCode::ArrowDown)
                        if mods.meta_key() && !mods.shift_key() =>
                    {
                        WindowAction::ScrollToPrompt
                    }
                    PhysicalKey::Code(KeyCode::ArrowUp) if mods.meta_key() && !mods.shift_key() => {
                        WindowAction::ScrollToTop
                    }
                    // `Cmd+Shift+[` and `Cmd+Shift+]` switch tabs; `Cmd+[` and
                    // `Cmd+]` switch splits.
                    PhysicalKey::Code(KeyCode::BracketRight)
                        if mods.meta_key() && mods.shift_key() =>
                    {
                        WindowAction::NextTab
                    }
                    PhysicalKey::Code(KeyCode::BracketLeft)
                        if mods.meta_key() && mods.shift_key() =>
                    {
                        WindowAction::PrevTab
                    }
                    PhysicalKey::Code(KeyCode::BracketRight) if mods.meta_key() => {
                        WindowAction::NextSplit
                    }
                    PhysicalKey::Code(KeyCode::BracketLeft) if mods.meta_key() => {
                        WindowAction::PrevSplit
                    }
                    // App chords by character, reached only when no physical-key
                    // arm above matched.
                    _ => match c.as_str() {
                        "n" if mods.meta_key() && !mods.shift_key() => WindowAction::NewWindow,
                        "t" if mods.meta_key() && !mods.shift_key() => WindowAction::NewTab,
                        "w" if mods.meta_key() && mods.alt_key() && mods.shift_key() => {
                            WindowAction::CloseAllWindows
                        }
                        "w" if mods.meta_key() && mods.alt_key() => WindowAction::CloseTab,
                        "w" if mods.meta_key() && !mods.shift_key() => WindowAction::CloseSurface,
                        "w" if mods.meta_key() && mods.shift_key() => WindowAction::CloseWindow,
                        "d" if mods.meta_key() && !mods.shift_key() => WindowAction::SplitRight,
                        "d" if mods.meta_key() && mods.shift_key() => WindowAction::SplitDown,
                        "o" if mods.meta_key() && mods.shift_key() => WindowAction::SplitLeft,
                        "i" if mods.meta_key() && mods.shift_key() => WindowAction::SplitUp,
                        // `Cmd+1`..9 select a tab by position.
                        c if mods.meta_key()
                            && !mods.shift_key()
                            && c.len() == 1
                            && c.chars().all(|ch| ch.is_ascii_digit()) =>
                        {
                            WindowAction::SwitchTab(
                                c.parse::<usize>().unwrap_or(1).saturating_sub(1),
                            )
                        }
                        _ => WindowAction::None,
                    },
                }
            }
            winit::event::WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                WindowAction::ImeCommit(text.to_owned())
            }
            winit::event::WindowEvent::Ime(winit::event::Ime::Enabled)
            | winit::event::WindowEvent::Ime(winit::event::Ime::Preedit(_, _)) => {
                WindowAction::ImePosition
            }
            _ => WindowAction::None,
        }
    }

    /// Routes a window event, window-level ones are handled here, the rest go
    /// to the hovered or focused surface.
    pub(crate) fn handle_event(
        &mut self,
        ev: winit::event::WindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        match ev {
            // Leaving the window must not blur the cursor; only a split-pane
            // focus change or `Focused(false)` does.
            winit::event::WindowEvent::PointerLeft { .. } => {}
            winit::event::WindowEvent::PointerEntered { .. } => {
                // The pointer is over the window, so a stalled redraw can be
                // recovered safely.
                if self.redraw_queued.get() {
                    self.present_now(clipboard);
                }
                self.route_hovered(&ev, clipboard);
            }
            winit::event::WindowEvent::Focused(true) => {
                // Fold the window focus back into the active pane.
                self.is_focused = true;
                self.shell.reactivate();
                // A workspace move can drop the frame callback; clear the
                // coalesce flag and commit once.
                self.redraw_queued.set(false);
                self.present_now(clipboard);
                self.request_redraw();
                self.route_hovered(&ev, clipboard);
            }
            winit::event::WindowEvent::Focused(false) => {
                self.is_focused = false;
                // Fade the scrollbar overlays; still route so `DEC 1004`
                // reaches the child.
                self.shell.blur_all();
                self.request_redraw();
                self.route_hovered(&ev, clipboard);
            }
            winit::event::WindowEvent::SurfaceResized(sz) if sz.width > 0 && sz.height > 0 => {
                self.resize_at = Some(Instant::now());
                self.set_resizing(true);
                self.resize(sz);
            }
            winit::event::WindowEvent::ScaleFactorChanged {
                scale_factor,
                mut surface_size_writer,
            } => {
                // Request the equivalent physical size for the new scale to
                // keep the logical size, and thus the grid, stable.
                {
                    let config = &self.renderer.config;
                    let w = config.width as f64 / self.scale_factor as f64 * scale_factor;
                    let h = config.height as f64 / self.scale_factor as f64 * scale_factor;
                    let _ = surface_size_writer.request_surface_size(PhysicalSize::new(
                        w.round() as u32,
                        h.round() as u32,
                    ));
                }
                self.set_scale_factor(scale_factor as f32);
            }
            winit::event::WindowEvent::RedrawRequested => {
                self.redraw(clipboard);
            }
            winit::event::WindowEvent::Occluded(false) => {
                // Re-arm the redraw skipped while occluded.
                self.is_occluded = false;
                self.request_redraw();
            }
            winit::event::WindowEvent::Occluded(true) => {
                // Stop driving redraws; clear `redraw_queued` so
                // `Occluded(false)` re-arms cleanly.
                self.is_occluded = true;
                self.redraw_queued.set(false);
            }
            winit::event::WindowEvent::MouseWheel { .. } => {
                self.shell.route_wheel(&ev);
            }
            winit::event::WindowEvent::PointerMoved { position, .. } => {
                // Hover-to-focus; record the position so the next click
                // focuses the clicked surface.
                self.shell.cursor_pos = Some(Vec2::new(position.x as f32, position.y as f32));
                self.shell.hover_at(Vec2::new(position.x as f32, position.y as f32), self.rect());
                self.request_redraw();
                self.route_mouse(&ev, clipboard);
            }
            winit::event::WindowEvent::PointerButton {
                state: winit::event::ElementState::Pressed,
                ..
            } if matches!(
                &ev,
                winit::event::WindowEvent::PointerButton {
                    button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
                    ..
                }
            ) =>
            {
                // A click focuses the surface, making it the split base.
                self.shell.focus_clicked(self.rect());
                self.request_redraw();
                self.route_hovered(&ev, clipboard);
            }
            winit::event::WindowEvent::PointerButton {
                state: winit::event::ElementState::Released,
                ..
            } if matches!(
                &ev,
                winit::event::WindowEvent::PointerButton {
                    button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
                    ..
                }
            ) =>
            {
                // The release must reach the surface owning the interaction,
                // not the hovered one.
                self.route_mouse(&ev, clipboard);
            }
            winit::event::WindowEvent::PointerButton { state, position, .. } => {
                let is_touch = matches!(
                    &ev,
                    winit::event::WindowEvent::PointerButton {
                        button: winit::event::ButtonSource::Touch { .. },
                        ..
                    }
                );
                if is_touch {
                    // Touch taps/drags arrive as pointer events; route them
                    // to the surface under the finger.
                    let x = position.x as f32;
                    let y = position.y as f32;
                    let phase = match state {
                        winit::event::ElementState::Pressed => winit::event::TouchPhase::Started,
                        winit::event::ElementState::Released => winit::event::TouchPhase::Ended,
                    };
                    if state == winit::event::ElementState::Pressed {
                        self.shell.cursor_pos = Some(Vec2::new(x, y));
                        self.shell.hover_at(Vec2::new(x, y), self.rect());
                    }
                    if let Some(s) = self.shell.hovered_surface_mut() {
                        s.forward_touch(phase, x, y);
                    }
                    self.request_redraw();
                } else {
                    self.route_hovered(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::ModifiersChanged(mods) => {
                // Modifiers are cached per surface; propagate to every surface,
                // or the others stay stale.
                let state = mods.state();
                self.shell.set_modifiers(state);
                self.route_hovered(&ev, clipboard);
            }
            // Keys and IME follow the cursor's pane; the pointer arms above
            // follow the pointer.
            winit::event::WindowEvent::KeyboardInput { .. } | winit::event::WindowEvent::Ime(_) => {
                self.route_focused(&ev, clipboard);
            }
            ev => {
                self.route_hovered(&ev, clipboard);
            }
        }
    }

    /// Routes `ev` to the hovered surface, if any.
    pub(crate) fn route_hovered(
        &mut self,
        ev: &winit::event::WindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        let Some(s) = self.shell.hovered_surface_mut() else {
            return;
        };
        s.handle_event(ev, clipboard);
    }

    /// Routes `ev` to the surface that owns the current mouse interaction, if
    /// any.
    pub(crate) fn route_mouse(
        &mut self,
        ev: &winit::event::WindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        let Some(s) = self.shell.mouse_surface_mut() else {
            return;
        };
        s.handle_event(ev, clipboard);
    }

    /// Routes `ev` to the focused surface, if any.
    pub(crate) fn route_focused(
        &mut self,
        ev: &winit::event::WindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        let Some(s) = self.shell.focused_surface_mut() else {
            return;
        };
        s.handle_event(ev, clipboard);
    }

    /// Scrolls the active surface to `target` px from the bottom.
    pub(crate) fn scroll_active_to(&mut self, target: f32) {
        self.shell.scroll_active_to(target);
        self.request_redraw();
    }
}
