// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The per-screen buffer type.

use compact_str::CompactString;
use jetfish_color::Palette;
use jetfish_command::decrqss_cursor_style;
use jetfish_geometry::Grid;
use jetfish_protocol::{Activity, Progress};
use vtty::{MouseTracking, TermFlags};

use crate::{BufferState, Mouse};

/// The per-screen buffer type, so `Screen` can reset/resize
/// both buffers uniformly.
pub trait State: Sized {
    /// Returns a fresh buffer with the given terminal dimensions.
    fn fresh(grid: Grid) -> Self;

    /// Resets this single buffer to power-on, content + pen + modes.
    fn reset(&mut self, grid: Grid) {
        *self = Self::fresh(grid);
    }

    /// Resizes the main buffer to at least `rows`, keep scrollback.
    fn resize_main(&mut self, rows: usize);

    /// Resizes the alternate buffer to exactly `rows`, fixed grid.
    fn resize_alt(&mut self, rows: usize);

    /// Returns immutable access to the per-buffer shell state.
    fn buf(&self) -> &BufferState;

    /// Returns mutable access to the per-buffer shell state.
    fn buf_mut(&mut self) -> &mut BufferState;

    /// Returns the per-buffer input-mode state, mouse, kitty keyboard,
    /// modifyOtherKeys.
    fn mouse(&self) -> &Mouse;

    /// Returns mutable access to the per-buffer input-mode state.
    fn mouse_mut(&mut self) -> &mut Mouse;

    /// Returns the buffer's shell activity state, `OSC 133` A/C/D + `OSC 9;4`.
    fn activity(&self) -> Activity {
        self.buf().activity
    }

    /// Returns the buffer's `OSC 9;4` progress-bar state.
    fn progress(&self) -> Progress {
        self.buf().progress
    }

    /// Returns the last `OSC 133` exit code, `D;<code>`, if any.
    fn shell_exit_code(&self) -> Option<i32> {
        self.buf().shell.exit_code
    }

    /// Returns the last `OSC 133` command line,
    /// `C;cmdline_url=...`, URL-decoded.
    fn shell_cmdline(&self) -> Option<&str> {
        self.buf().shell.cmdline.as_deref()
    }

    /// Returns the `DECRQSS` ` q` cursor-style reply, `1`..`6` plus blink.
    fn decrqss_cursor_style_value(&self) -> (bool, CompactString) {
        (
            true,
            decrqss_cursor_style(
                self.buf().cursor_shape,
                self.buf().flags.contains(TermFlags::CURSOR_BLINK),
            ),
        )
    }

    /// Computes the `DECRQSS` reply value for a queried setting,
    /// `r`/`m`/`q`/`s`/`t`: returns `(valid, value)`.
    fn decrqss_value(&self, setting: &[u8], grid: Grid, palette: &[u32]) -> (bool, CompactString);

    /// Returns the per-buffer palette override, materialized from the theme
    /// default on first mutation.
    fn palette(&mut self) -> &mut Option<Palette> {
        &mut self.buf_mut().palette
    }

    /// Returns the per-buffer palette override, read-only,
    /// [`State::palette`] mutates.
    fn palette_ref(&self) -> Option<&Palette> {
        self.buf().palette.as_ref()
    }

    /// Returns the active kitty keyboard protocol flag bitfield,
    /// `0` = legacy.
    fn keyboard_flags(&self) -> u8;

    /// Performs `DECSTR` / `RIS`.
    ///
    /// Resets the kitty flags and the push/pop stack.
    fn keyboard_reset(&mut self) {}

    /// Returns `true` if `DECCKM` application cursor keys mode is active.
    fn application_cursor(&self) -> bool {
        self.buf().flags.contains(TermFlags::CURSOR_KEYS)
    }

    /// Returns `true` if `DECKPAM` application keypad mode is active.
    fn application_keypad(&self) -> bool {
        self.buf().flags.contains(TermFlags::KEYPAD_KEYS)
    }

    /// Returns `true` if `DECBKM` backarrow key mode is active.
    ///
    /// Backspace is `\x08`.
    fn backarrow(&self) -> bool {
        self.buf().flags.contains(TermFlags::BACKARROW_KEY_MODE)
    }

    /// Returns `true` if `DEC 1035` numlock-ignore mode is active, the keypad is
    /// always numeric.
    fn numlock_ignored(&self) -> bool {
        self.buf().flags.contains(TermFlags::NUMLOCK)
    }

    /// Returns `true` if bracketed paste, `CSI ?2004h` is active.
    fn bracketed_paste(&self) -> bool {
        self.buf().flags.contains(TermFlags::BRACKETED_PASTE)
    }

    /// Returns `true` if synchronized output mode, `CSI ?2026h` is active.
    fn synchronized_output_active(&self) -> bool {
        self.buf().flags.contains(TermFlags::SYNC_OUTPUT)
    }

    /// Returns the exclusive mouse tracking mode.
    ///
    /// - `0` = off.
    /// - `9` = `X10`.
    /// - `1000` = press.
    /// - `1002` = drag.
    /// - `1003` = any motion.
    fn mouse_mode(&self) -> u16;

    /// Returns the mouse tracking modes, for `SGR`/X10 mouse reports.
    fn mouse_tracking(&self) -> MouseTracking;
}
