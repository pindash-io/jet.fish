// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input protocol state.
//!
//! Mouse-tracking and keyboard modes the window reads to encode events.

use alloc::vec::Vec;

use jetfish_shell::State as _;
use vtty::{MouseButton, TermFlags};

use crate::CellScreen;

impl CellScreen {
    /// Returns the `SCP` character path, `CSI Ps sp k`.
    ///
    /// `0` default, `1` ltr, `2` rtl.
    #[must_use]
    pub fn char_path(&self) -> u8 {
        self.char_path
    }

    /// Returns `true` if the `SGR` mouse protocol, `CSI ?1006h` is on.
    #[must_use]
    pub fn mouse_sgr(&self) -> bool {
        self.mouse.sgr()
    }

    /// Returns `true` if the `SGR`-pixel mouse protocol, `CSI ?1016h` is on.
    #[must_use]
    pub fn mouse_pixel(&self) -> bool {
        self.mouse.pixel()
    }

    /// Returns `true` if the urxvt mouse protocol, `CSI ?1015h`
    /// is on, tracked only.
    #[must_use]
    pub fn mouse_urxvt(&self) -> bool {
        self.buf.flags.contains(TermFlags::MOUSE_URXVT)
    }

    /// Encodes a mouse event in the active protocol, or `None` when tracking
    /// is off.
    #[must_use]
    pub fn encode_mouse(
        &self,
        button: MouseButton,
        x: u16,
        y: u16,
        pressed: bool,
    ) -> Option<Vec<u8>> {
        jetfish_protocol::encode_mouse_report(
            button,
            self.mouse_tracking(),
            self.shared.cell,
            x,
            y,
            pressed,
        )
    }
}
