// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! SGR 5 text-blink + cursor-blink + resize phases.

use std::sync::atomic::{AtomicU8, Ordering};

/// Bit 0: SGR 5 text-blink on/off.
const TEXT_BLINK: u8 = 1 << 0;
/// Bit 1: DEC 12 cursor-blink on/off.
const CURSOR_BLINK: u8 = 1 << 1;
/// Bit 2: a live resize forces the cursor visible (no blink jump).
const RESIZING: u8 = 1 << 2;

/// The packed blink-phase state. One `AtomicU8`, so a frame reads a consistent
/// snapshot; three atomics could be seen torn.
static PHASE: AtomicU8 = AtomicU8::new(TEXT_BLINK | CURSOR_BLINK);

/// The blink and resize phases, one flag set.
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

    /// Whether a live resize is currently in progress.
    #[inline]
    pub fn is_resizing() -> bool {
        PHASE.load(Ordering::Relaxed) & RESIZING != 0
    }

    /// Whether the current blink phase shows blinking text.
    #[inline]
    pub fn blink_on() -> bool {
        PHASE.load(Ordering::Relaxed) & TEXT_BLINK != 0
    }

    /// Flip the text blink phase; returns the new phase.
    #[inline]
    pub fn toggle_blink() -> bool {
        (PHASE.fetch_xor(TEXT_BLINK, Ordering::Relaxed) & TEXT_BLINK) == 0
    }

    /// Whether the current cursor-blink phase shows a blinking cursor.
    #[inline]
    pub fn cursor_blink_on() -> bool {
        // A live resize keeps the cursor steady; one load reads both the resize
        // and cursor flags together instead of two torn-able loads.
        let phase = PHASE.load(Ordering::Relaxed);
        phase & RESIZING != 0 || phase & CURSOR_BLINK != 0
    }

    /// Flip the cursor-blink phase; returns the new phase.
    #[inline]
    pub fn toggle_cursor_blink() -> bool {
        (PHASE.fetch_xor(CURSOR_BLINK, Ordering::Relaxed) & CURSOR_BLINK) == 0
    }

    /// Resets the cursor-blink phase to on (the cursor is shown). Called on key
    /// input so typing cancels the blink and the cursor stays visible.
    #[inline]
    pub fn reset_cursor_blink() {
        PHASE.fetch_or(CURSOR_BLINK, Ordering::Relaxed);
    }
}
