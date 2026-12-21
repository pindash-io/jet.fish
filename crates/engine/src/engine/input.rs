// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input facet.
//!
//! Keyboard, mouse, paste, focus, and tracking-mode queries.

/// A facet that handles key, mouse, paste and focus events.
///
/// Reports the tracking modes.
pub trait Input {
    /// Handles a full key event with the typed text.
    fn handle_key_event(&mut self, _key: &vtty::Key, _mods: vtty::Modifiers, _text: Option<&str>) {}

    /// Returns `true` if raw modifier-key events are wanted.
    fn wants_modifier_keys(&self) -> bool {
        false
    }

    /// Pastes text into the terminal.
    fn handle_paste(&mut self, _text: &str) {}

    /// Handles a mouse event at a cell.
    fn handle_mouse(&mut self, _button: vtty::MouseButton, _x: u16, _y: u16, _pressed: bool) {}

    /// Reports a focus change.
    fn report_focus(&mut self, _focused: bool) {}

    /// Sets whether this surface's cursor renders active.
    ///
    /// Distinct from [`Self::report_focus`], which never emits `DEC 1004`.
    fn set_activated(&mut self, _activated: bool) {}

    /// Shows the cursor. Resets the blink timer.
    fn reset_cursor_blink(&mut self) {}

    /// Returns the active mouse tracking mode.
    fn mouse_mode(&self) -> u16 {
        0
    }

    /// Returns `true` if mouse tracking is enabled.
    fn mouse_tracking(&self) -> bool {
        self.mouse_mode() != 0
    }

    /// Returns `true` if `DEC 1003` any-motion tracking is enabled.
    fn mouse_any_motion(&self) -> bool {
        self.mouse_mode() == 1003
    }

    /// Returns `true` if `DEC 1002` button-motion tracking is enabled.
    fn mouse_button_motion(&self) -> bool {
        self.mouse_mode() == 1002
    }
}
