// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Mouse tracking state.

use vtty::{MouseTracking, TermFlags};

/// The mouse tracking state.
///
/// The tracking mode is a single `u16`, and the protocol flags reuse
/// [`MouseTracking`] bitflags.
#[derive(Clone, Copy, Debug)]
pub struct Mouse {
    /// The tracking mode. The modes are mutually exclusive.
    ///
    /// - `0` = off.
    /// - `9` = `X10`.
    /// - `1000` = press.
    /// - `1002` = drag.
    /// - `1003` = any motion.
    pub mode: u16,
    /// The protocol flags, `DEC 1006` `SGR`, `1005` UTF-8, `1016` pixel.
    pub flags: MouseTracking,
    /// The focus in/out reporting, `DEC 1004`.
    pub focus: bool,
    /// The alternate scroll, `DEC 1007`, wheel sends arrow keys.
    pub alternate_scroll: bool,
}

impl Mouse {
    /// The default mouse state.
    ///
    /// Tracking off, no protocol flags, no focus reporting,
    /// no alternate scroll.
    pub const DEFAULT: Self =
        Self { mode: 0, flags: MouseTracking::DEFAULT, focus: false, alternate_scroll: false };

    /// The tracking modes by DEC private-mode number, 9 / 1000 / 1002 / 1003,
    /// which are mutually exclusive. `0` is off.
    pub const MODE_OFF: u16 = 0;
    /// The X10 mode, `DEC 9`: button press only.
    pub const MODE_X10: u16 = 9;
    /// The normal tracking mode, `DEC 1000`: press + release.
    pub const MODE_NORMAL: u16 = 1000;
    /// The button-event tracking mode, `DEC 1002`.
    ///
    /// Press + release + button-held motion.
    pub const MODE_BUTTON: u16 = 1002;
    /// The any-event tracking mode, `DEC 1003`: every motion event.
    pub const MODE_ANY: u16 = 1003;
    /// The highest DEC private-mode number the `u16` mode stores.
    pub const MAX_PRIVATE_PARAM: i32 = u16::MAX as i32;

    /// Returns the full tracking summary.
    ///
    /// Protocol flags plus the bits derived from the exclusive
    /// tracking [`Self::mode`].
    #[must_use]
    #[inline]
    pub const fn tracking(&self) -> MouseTracking {
        let mode_flags = match self.mode {
            Self::MODE_OFF => MouseTracking::DEFAULT,
            Self::MODE_X10 => MouseTracking::ENABLED.union(MouseTracking::X10),
            Self::MODE_ANY => MouseTracking::ENABLED.union(MouseTracking::ANY_MOTION),
            _ => MouseTracking::ENABLED,
        };
        let tracked =
            MouseTracking::ENABLED.union(MouseTracking::X10).union(MouseTracking::ANY_MOTION);
        self.flags.difference(tracked).union(mode_flags)
    }

    /// Sets `flag` to `on`, the const form of the bitflags `set`.
    #[inline]
    pub const fn set(&mut self, flag: MouseTracking, on: bool) {
        self.flags = if on { self.flags.union(flag) } else { self.flags.difference(flag) };
    }

    /// Flips `flag`, the const form of the bitflags `toggle`.
    #[inline]
    pub const fn toggle(&mut self, flag: MouseTracking) {
        self.flags = self.flags.symmetric_difference(flag);
    }

    /// `SGR` mouse protocol, `DEC 1006`.
    #[must_use]
    #[inline]
    pub const fn sgr(&self) -> bool {
        self.flags.contains(MouseTracking::SGR)
    }

    /// Returns `true` if UTF-8 mouse reporting, `DEC 1005` is enabled.
    #[must_use]
    #[inline]
    pub const fn utf8(&self) -> bool {
        self.flags.contains(MouseTracking::UTF8)
    }

    /// `SGR`-pixel mouse protocol, `DEC 1016`.
    #[must_use]
    #[inline]
    pub const fn pixel(&self) -> bool {
        self.flags.contains(MouseTracking::PIXEL)
    }

    /// `DEC 1004` focus report, `CSI I` focus-in / `CSI O` focus-out,
    /// or `None` when focus reporting is disabled.
    #[must_use]
    #[inline]
    pub const fn focus_report(&self, focused: bool) -> Option<&'static [u8]> {
        if !self.focus {
            return None;
        }
        Some(if focused { b"\x1b[I" } else { b"\x1b[O" })
    }

    /// `DECSTR`, soft reset: clears the focus, UTF-8 and alternate-scroll modes,
    /// while the exclusive tracking mode and the `SGR`/pixel flags survive.
    #[inline]
    pub const fn soft_reset(&mut self) {
        self.focus = false;
        self.set(MouseTracking::UTF8, false);
        self.alternate_scroll = false;
    }

    /// Returns the state of a mouse-tracking mode for `DECRQM`, `CSI ?Ps$p`,
    /// or `None` when `mode` is not a mouse mode.
    #[must_use]
    #[inline]
    pub const fn mode_state(&self, mode: TermFlags) -> Option<bool> {
        if mode.contains(TermFlags::MOUSE_X10) {
            return Some(self.mode == Self::MODE_X10);
        }
        if mode.contains(TermFlags::MOUSE_NORMAL) {
            return Some(self.mode == Self::MODE_NORMAL);
        }
        if mode.contains(TermFlags::MOUSE_BUTTON) {
            return Some(self.mode == Self::MODE_BUTTON);
        }
        if mode.contains(TermFlags::MOUSE_ANY) {
            return Some(self.mode == Self::MODE_ANY);
        }
        if mode.contains(TermFlags::MOUSE_SGR) {
            return Some(self.sgr());
        }
        if mode.contains(TermFlags::FOCUS) {
            return Some(self.focus);
        }
        if mode.contains(TermFlags::UTF8_MOUSE) {
            return Some(self.utf8());
        }
        if mode.contains(TermFlags::ALTERNATE_SCROLL) {
            return Some(self.alternate_scroll);
        }
        if mode.contains(TermFlags::MOUSE_PIXEL) {
            return Some(self.pixel());
        }
        None
    }

    /// Applies a mouse-tracking toggle, `CSI ?Ps h/l`.
    ///
    /// An exclusive mode, a protocol flag, focus reporting or alternate
    /// scroll. `true` if consumed.
    #[must_use]
    #[inline]
    pub const fn set_mode(&mut self, mode: TermFlags, on: bool) -> bool {
        if mode.contains(TermFlags::MOUSE_X10) {
            self.mode = if on { Self::MODE_X10 } else { Self::MODE_OFF };
            return true;
        }
        const MOUSE_ON: TermFlags =
            TermFlags::MOUSE_NORMAL.union(TermFlags::MOUSE_BUTTON).union(TermFlags::MOUSE_ANY);
        if mode.intersects(MOUSE_ON) {
            self.mode = if on {
                let param = mode.private_param();
                if matches!(param, 0..=Self::MAX_PRIVATE_PARAM) {
                    param as u16
                } else {
                    Self::MODE_OFF
                }
            } else {
                Self::MODE_OFF
            };
            return true;
        }
        if mode.contains(TermFlags::MOUSE_SGR) {
            self.set(MouseTracking::SGR, on);
            return true;
        }
        if mode.contains(TermFlags::FOCUS) {
            self.focus = on;
            return true;
        }
        if mode.contains(TermFlags::UTF8_MOUSE) {
            self.set(MouseTracking::UTF8, on);
            return true;
        }
        if mode.contains(TermFlags::ALTERNATE_SCROLL) {
            self.alternate_scroll = on;
            return true;
        }
        if mode.contains(TermFlags::MOUSE_PIXEL) {
            self.set(MouseTracking::PIXEL, on);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exclusive_tracking_mode_replaces_the_previous_one() {
        let mut m = Mouse::DEFAULT;
        assert_eq!(m.tracking(), MouseTracking::empty());
        assert!(m.set_mode(TermFlags::MOUSE_BUTTON, true));
        assert_eq!(m.mode, Mouse::MODE_BUTTON);
        // Tracking modes are one-of: enabling another replaces the first.
        assert!(m.set_mode(TermFlags::MOUSE_ANY, true));
        assert_eq!(m.mode, Mouse::MODE_ANY);
        // Disabling the active one turns tracking off.
        assert!(m.set_mode(TermFlags::MOUSE_ANY, false));
        assert_eq!(m.mode, Mouse::MODE_OFF);
    }

    #[test]
    fn the_protocol_flags_survive_a_tracking_toggle() {
        let mut m = Mouse::DEFAULT;
        assert!(m.set_mode(TermFlags::MOUSE_SGR, true));
        let _ = m.set_mode(TermFlags::MOUSE_NORMAL, true);
        let _ = m.set_mode(TermFlags::MOUSE_NORMAL, false);
        assert!(m.sgr(), "protocol flags are not tracking modes");
    }
}
