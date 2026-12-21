// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `SGR 5` text blink, cursor blink and resize phases.

use core::sync::atomic::{AtomicU8, Ordering};

/// Bit 0, `SGR 5` text-blink on/off.
const TEXT_BLINK: u8 = 1 << 0;
/// Bit 1, `DEC 12` cursor-blink on/off.
const CURSOR_BLINK: u8 = 1 << 1;
/// Bit 2, a live resize forces the cursor visible, no blink jump.
const RESIZING: u8 = 1 << 2;

/// The packed blink-phase state.
///
/// One `AtomicU8`, so a frame reads a consistent snapshot. Three atomics
/// could be seen torn.
static PHASE: AtomicU8 = AtomicU8::new(TEXT_BLINK | CURSOR_BLINK);

/// The blink and resize phases, as one packed flag set.
#[derive(Debug)]
pub struct Phase;

impl Phase {
    /// Sets the resize flag.
    ///
    /// `true` on a resize event, `false` once it settles.
    #[inline]
    pub fn set_resizing(resizing: bool) {
        if resizing {
            PHASE.fetch_or(RESIZING, Ordering::Relaxed);
        } else {
            PHASE.fetch_and(!RESIZING, Ordering::Relaxed);
        }
    }

    /// Returns `true` if a live resize is currently in progress.
    #[must_use]
    #[inline]
    pub fn is_resizing() -> bool {
        PHASE.load(Ordering::Relaxed) & RESIZING != 0
    }

    /// Returns `true` if the current blink phase shows blinking text.
    #[must_use]
    #[inline]
    pub fn blink_on() -> bool {
        PHASE.load(Ordering::Relaxed) & TEXT_BLINK != 0
    }

    /// Flips the text blink phase, returning the new phase.
    #[inline]
    pub fn toggle_blink() -> bool {
        (PHASE.fetch_xor(TEXT_BLINK, Ordering::Relaxed) & TEXT_BLINK) == 0
    }

    /// Returns `true` if the current cursor-blink phase shows a blinking cursor.
    #[must_use]
    #[inline]
    pub fn cursor_blink_on() -> bool {
        // A live resize keeps the cursor steady. One load reads both the
        // resize and cursor flags together instead of two torn-able loads.
        let phase = PHASE.load(Ordering::Relaxed);
        phase & RESIZING != 0 || phase & CURSOR_BLINK != 0
    }

    /// Flips the cursor-blink phase, returning the new phase.
    #[inline]
    pub fn toggle_cursor_blink() -> bool {
        (PHASE.fetch_xor(CURSOR_BLINK, Ordering::Relaxed) & CURSOR_BLINK) == 0
    }

    /// Resets the cursor-blink phase to on, the cursor is shown.
    ///
    /// Called on key input so typing cancels the blink and the cursor stays
    /// visible.
    #[inline]
    pub fn reset_cursor_blink() {
        PHASE.fetch_or(CURSOR_BLINK, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// The phases live in one process-wide atomic, so the tests serialize.
    static LOCK: Mutex<()> = Mutex::new(());

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        crate::lock(&LOCK)
    }

    #[test]
    fn toggle_flips_the_phase_and_reports_the_new_one() {
        let _g = lock();
        let before = Phase::blink_on();
        assert_eq!(Phase::toggle_blink(), !before);
        assert_eq!(Phase::blink_on(), !before);
        assert_eq!(Phase::toggle_blink(), before, "a second flip restores it");
    }

    #[test]
    fn a_live_resize_keeps_the_cursor_steady() {
        let _g = lock();
        // Restore the process-wide resize flag on drop, even on a panic.
        let _restore = std::mem::DropGuard::new((), |_| Phase::set_resizing(false));
        Phase::set_resizing(true);
        assert!(Phase::is_resizing());
        assert!(
            Phase::cursor_blink_on(),
            "the cursor shows through a resize regardless of its blink phase"
        );
    }

    #[test]
    fn resetting_the_cursor_blink_shows_it() {
        let _g = lock();
        // Leave the blink phase on when the test exits, even on a panic.
        let _restore = std::mem::DropGuard::new((), |_| Phase::reset_cursor_blink());
        if Phase::cursor_blink_on() {
            Phase::toggle_cursor_blink();
        }
        assert!(!Phase::cursor_blink_on());
        Phase::reset_cursor_blink();
        assert!(Phase::cursor_blink_on());
    }
}
