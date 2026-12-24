// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input impl, key and mouse encoding into the PTY.

use super::*;

impl Input for CellTerm {
    /// Encodes and writes a key press.
    fn handle_key_event(&mut self, key: &vtty::Key, mods: vtty::Modifiers, text: Option<&str>) {
        let Some(b) = self.0.encode_input_key_event(key, mods, vtty::KeyEventKind::Press, text)
        else {
            return;
        };
        self.0.write_key(key, mods, b.as_bytes());
    }

    /// Returns `true` if kitty `report_all_keys`, flag 8 wants
    /// raw modifier-key events.
    fn wants_modifier_keys(&self) -> bool {
        self.0.kitty_report_all_keys()
    }

    fn handle_paste(&mut self, text: &str) {
        let bytes = jetfish_runtime::paste_bytes(text, self.0.state.bracketed_paste());
        log::info!(target: "pty.in",
            "eng={} paste={} bytes: {}",
            self.0.id,
            text.len(),
            escape_bytes(bytes.as_slice())
        );
        self.0.write_pty(&bytes);
    }

    fn handle_mouse(&mut self, button: vtty::MouseButton, x: u16, y: u16, pressed: bool) {
        let Some(bytes) = self.0.encode_input_mouse(button, x, y, pressed) else {
            return;
        };
        log::info!(target: "pty.in",
            "eng={} mouse={:?} x={} y={} pressed={} bytes: {}",
            self.0.id,
            button,
            x,
            y,
            pressed,
            escape_bytes(&bytes)
        );
        self.0.write_pty(&bytes);
    }

    fn mouse_mode(&self) -> u16 {
        self.0.state.mouse_mode()
    }

    fn report_focus(&mut self, focused: bool) {
        // `DEC 1004` focus reporting to the child.
        let Some(bytes) = self.0.state.report_focus(focused) else {
            return;
        };
        self.0.write_pty(&bytes);
    }

    fn set_activated(&mut self, activated: bool) {
        // Visual cursor state, no `DEC 1004`.
        if self.0.ext.view.activated == activated {
            return;
        }
        self.0.ext.view.activated = activated;
        self.0.ext.shaping.layout_gen = self.0.ext.shaping.layout_gen.wrapping_add(1);
    }

    fn reset_cursor_blink(&mut self) {
        // Reset the blink phase to on and bump the layout generation.
        self.0.ext.shaping.layout_gen = self.0.ext.shaping.layout_gen.wrapping_add(1);
        jetfish_globals::Phase::reset_cursor_blink();
    }
}
