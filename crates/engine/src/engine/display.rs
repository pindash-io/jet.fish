// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Display facet.
//!
//! Active buffer and synchronized-output mode.

/// A facet that reports the active buffer and output-framing mode.
pub trait Display {
    /// Returns `true` if the alternate buffer is active.
    fn is_alt(&self) -> bool {
        false
    }

    /// Returns `true` if a main-screen TUI with `DEC 2026` synchronized output is active.
    fn is_main_tui(&self) -> bool {
        false
    }

    /// Returns `true` if a TUI just exited and the anchor is held.
    ///
    /// The shell's prompt redraw then doesn't re-anchor the content down.
    fn post_tui(&self) -> bool {
        false
    }

    /// Returns `true` if `DEC 2026` synchronized output is active.
    fn synchronized_output_active(&self) -> bool {
        false
    }

    /// Returns `true` if output is framed.
    ///
    /// Either by explicit `DEC 2026` sync or by the alt screen's implicit
    /// post-resize frame, the old-format TUI redraw.
    fn framed_output_active(&self) -> bool {
        self.synchronized_output_active()
    }
}
