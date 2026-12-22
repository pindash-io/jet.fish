// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Paste, IME, zoom and clipboard actions.

use super::*;

impl Window {
    /// Pastes the system clipboard into the active surface.
    pub(crate) fn paste(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let Some(s) = self.shell.focused_surface_mut() else {
            return;
        };
        s.paste(clipboard);
        self.request_redraw();
    }

    /// Commits an IME composition into the active surface.
    pub(crate) fn ime_commit(&mut self, text: &str) {
        let Some(s) = self.shell.focused_surface_mut() else {
            return;
        };
        s.engine.handle_paste(text);
        self.request_redraw();
    }

    /// Positions the native IME popup at the active surface's cursor cell.
    pub(crate) fn position_ime(&mut self) {
        let w = self.renderer.window.clone();
        let (cell, cursor_width, cell_size, scroll_lines, rect, pad) = {
            let Some(surf) = self.shell.focused_surface() else {
                return;
            };
            let cell_size = surf.engine.cell_size().max(Vec2::ONE);
            (
                surf.engine.cursor_cell(),
                surf.engine.cursor_width(),
                cell_size,
                (surf.scroll.y / cell_size.y).floor() as i64,
                surf.rect,
                surf.pad(),
            )
        };
        // Skip the `set_ime_cursor_area` request when the cursor cell and
        // scroll line are unchanged.
        let key = (cell, scroll_lines);
        if self.ime_enabled && self.last_ime_cell == Some(key) {
            return;
        }
        self.last_ime_cell = Some(key);
        let win = w.surface_size();
        let (pos, size) = ime_cursor_area(
            cell,
            cursor_width,
            cell_size,
            scroll_lines,
            rect,
            pad,
            UVec2::new(win.width, win.height),
        );
        let pos = winit::dpi::PhysicalPosition::new(pos.x, pos.y);
        let size = PhysicalSize::new(size.x, size.y);
        let request_data = ImeRequestData::default()
            .with_hint_and_purpose(ImeHint::NONE, ImePurpose::Normal)
            .with_cursor_area(pos.into(), size.into());
        if self.ime_enabled {
            let _ = w.request_ime_update(ImeRequest::Update(request_data));
        } else {
            // The first request must enable the IME; `Update` before `Enable`
            // fails.
            let capabilities = ImeCapabilities::new().with_cursor_area().with_hint_and_purpose();
            if let Some(enable) = ImeEnableRequest::new(capabilities, request_data)
                && w.request_ime_update(ImeRequest::Enable(enable)).is_ok()
            {
                self.ime_enabled = true;
            }
        }
    }

    /// Zooms the active surface's font.
    pub(crate) fn zoom_font(&mut self, delta: f32) {
        let Some(s) = self.shell.focused_surface_mut() else {
            return;
        };
        s.zoom_font(&mut self.renderer.gpu, delta);
    }

    /// Copies the active surface's selection.
    pub(crate) fn copy_selection(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let Some(s) = self.shell.focused_surface_mut() else {
            return;
        };
        s.copy_selection(clipboard);
    }

    /// Copies the active surface's most recent command output.
    pub(crate) fn copy_command_output(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let Some(s) = self.shell.focused_surface_mut() else {
            return;
        };
        if let Some(text) = s.engine.command_output_text()
            && !text.is_empty()
            && let Some(cb) = clipboard
        {
            let _ = cb.set_text(&text);
        }
    }

    /// Closes the active surface when its terminal child exited.
    ///
    /// Returns `true` when the window has no tabs left.
    pub(crate) fn close_exited(&mut self) -> bool {
        let Some(tab) = self.shell.active_tab() else {
            return true;
        };
        let hovered = tab.hovered;
        if tab.surfaces.get(hovered).is_some_and(|s| s.engine.exited()) {
            if let Some(tab) = self.shell.active_tab_mut() {
                tab.focused = hovered;
            }
            return self.close_surface();
        }
        false
    }
}
