// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The input accessors for a whole screen.

use glam::USizeVec2;
use vtty::MouseTracking;

use super::state::State;

/// The input accessors for a whole screen.
///
/// Most delegate to [`State`]. A concrete impl supplies
/// the grid and cell size.
pub trait TermInput {
    /// The active buffer state, which implements [`State`].
    type State: State;
    /// Returns the active buffer state.
    fn state(&self) -> &Self::State;
    /// Returns the terminal grid size in cells, `.x` = cols, `.y` = rows.
    fn grid(&self) -> USizeVec2;
    /// Returns the grid cell size in whole pixels, for pixel mouse reports.
    fn cell_px(&self) -> USizeVec2;

    /// Returns the active kitty keyboard protocol flag bitfield,
    /// `0` = legacy.
    fn keyboard_flags(&self) -> u8 {
        self.state().keyboard_flags()
    }

    /// Returns `true` if `DECCKM` application cursor keys mode is active.
    fn application_cursor(&self) -> bool {
        self.state().application_cursor()
    }

    /// Returns `true` if `DECKPAM` application keypad mode is active.
    fn application_keypad(&self) -> bool {
        self.state().application_keypad()
    }

    /// Returns `true` if `DECBKM` backarrow key mode is active.
    ///
    /// Backspace is `\x08`.
    fn backarrow(&self) -> bool {
        self.state().backarrow()
    }

    /// Returns `true` if `DEC 1035` numlock-ignore mode is active.
    fn numlock_ignored(&self) -> bool {
        self.state().numlock_ignored()
    }

    /// Returns `true` if bracketed paste, `CSI ?2004h` is active.
    fn bracketed_paste(&self) -> bool {
        self.state().bracketed_paste()
    }

    /// Returns `true` if synchronized output mode, `CSI ?2026h` is active.
    fn synchronized_output_active(&self) -> bool {
        self.state().synchronized_output_active()
    }

    /// Returns the exclusive mouse tracking mode.
    ///
    /// - `0` = off.
    /// - `9` = `X10`.
    /// - `1000` = press.
    /// - `1002` = drag.
    /// - `1003` = any motion.
    fn mouse_mode(&self) -> u16 {
        self.state().mouse_mode()
    }

    /// Returns the mouse tracking modes, for `SGR`/X10 mouse reports.
    fn mouse_tracking(&self) -> MouseTracking {
        self.state().mouse_tracking()
    }
}
