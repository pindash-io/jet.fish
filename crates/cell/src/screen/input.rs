// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input protocol state.
//!
//! Mouse-tracking and keyboard modes the window reads to encode events.

use jetfish_shell::State as _;
use vtty::{MouseButton, TermFlags};

use crate::CellScreen;

impl CellScreen {
    /// The SCP character path (`CSI Ps sp k`).
    ///
    /// 0 default, 1 ltr, 2 rtl.
    #[must_use]
    pub fn char_path(&self) -> u8 {
        self.char_path
    }

    /// SGR mouse protocol (`CSI ?1006h`).
    pub fn mouse_sgr(&self) -> bool {
        self.mouse.sgr()
    }

    /// SGR-pixel mouse protocol (`CSI ?1016h`).
    pub fn mouse_pixel(&self) -> bool {
        self.mouse.pixel()
    }

    /// urxvt mouse protocol (`CSI ?1015h`), tracked only.
    pub fn mouse_urxvt(&self) -> bool {
        self.buf.flags.contains(TermFlags::MOUSE_URXVT)
    }

    /// Encode a mouse event in the active protocol (SGR/X10, optionally
    /// SGR-pixel), or `None` when mouse tracking is off. `x`/`y` are 0-based
    /// cell coordinates; DEC 1016 converts them to 0-based pixels, which the
    /// shared encoder emits as 1-based (xterm/herdr pixel protocol).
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
