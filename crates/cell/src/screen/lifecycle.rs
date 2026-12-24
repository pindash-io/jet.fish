// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Lifecycle + modes.
//!
//! `OSC` state, mode management, and reset/alt-screen transitions.

use alloc::collections::VecDeque;
use alloc::vec;

use jetfish_line::Line;
use jetfish_protocol::AltScreenSwitch;
use jetfish_style::Attrs;
use vtty::TermFlags;

use super::{CellScreen, Flags, State, clamp_col};

/// The modes whose transition is more than one bit.
///
/// Mouse tracking, the alt-screen switches, and origin/left-right margins.
const COMPLEX_MODE: TermFlags = TermFlags::MOUSE_X10
    .union(TermFlags::MOUSE_NORMAL)
    .union(TermFlags::MOUSE_BUTTON)
    .union(TermFlags::MOUSE_ANY)
    .union(TermFlags::MOUSE_SGR)
    .union(TermFlags::MOUSE_PIXEL)
    .union(TermFlags::UTF8_MOUSE)
    .union(TermFlags::FOCUS)
    .union(TermFlags::ALTERNATE_SCROLL)
    .union(TermFlags::ALT_SCREEN)
    .union(TermFlags::ALT_SCREEN_1047)
    .union(TermFlags::ALT_SCREEN_1049)
    .union(TermFlags::ORIGIN)
    .union(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN);

impl CellScreen {
    /// Returns the current window title, if set, `OSC 0/1/2`.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.shared.window_title.title.as_deref()
    }

    /// Returns the reported working directory, `OSC 7`.
    #[must_use]
    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// Returns the last shell-integration marker, `OSC 133 A/B/C/D`.
    #[must_use]
    pub fn shell_marker(&self) -> Option<u8> {
        (self.buf.shell.action != 0).then_some(self.buf.shell.action)
    }

    /// Returns the 0-based row of the last `OSC 133 A`.
    #[must_use]
    pub fn prompt_start_row(&self) -> Option<usize> {
        self.prompt_start_row
    }

    /// Returns the 0-based row of the last `OSC 133 C`, command output start.
    #[must_use]
    pub fn output_start_row(&self) -> Option<usize> {
        self.output_start_row
    }

    /// Returns the 0-based row of the last `OSC 133 B`, user input start.
    #[must_use]
    pub fn input_start_row(&self) -> Option<usize> {
        self.input_start_row
    }

    /// Returns the last `OSC 133` prompt/command id, `aid=`, if any.
    #[must_use]
    pub fn shell_aid(&self) -> Option<&str> {
        self.buf.shell.aid.as_deref()
    }

    /// Sets or resets a mode.
    pub(crate) fn set_mode(&mut self, mode: TermFlags, on: bool) {
        // The shapes TUIs toggle every frame are one flag bit.
        if !mode.intersects(COMPLEX_MODE) {
            // Showing the cursor restarts the blink.
            if on && mode.contains(TermFlags::CURSOR_VISIBLE) {
                jetfish_globals::Phase::reset_cursor_blink();
            }
            if on && mode.contains(TermFlags::BRACKETED_PASTE) {
                // The shell is ready for input: the prompt title is done, so
                // the prompt rows wrap instead of clipping.
                self.scratch.set(Flags::INPUT_STARTED, true);
            }
            self.buf.flags.set(mode, on);
            return;
        }
        if self.mouse.set_mode(mode, on) {
            return;
        }
        if let Some(switch) = jetfish_protocol::alt_screen_action(mode, on) {
            if on {
                self.enter_alt_screen(switch);
            } else {
                self.leave_alt_screen(switch);
            }
            return;
        }
        if mode.contains(TermFlags::ORIGIN) {
            self.buf.flags.set(TermFlags::ORIGIN, on);
            // Origin mode homes the cursor, region top on enable, viewport origin on
            // disable; homing clears the pending wrap.
            self.home_cursor(0);
            return;
        }
        if mode.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN) {
            // `DECLRMM`, `CSI ?69h/l` enables/disables the `DECSLRM`
            // margins. Reset reverts to full width; the stored margins are
            // kept.
            self.buf.flags.set(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN, on);
            if !on {
                self.reset_left_right_margin();
            }
            return;
        }
        // All other simple modes live directly in `flags`, `TermFlags`.
        self.buf.flags.set(mode, on);
    }

    /// Performs a full reset, `RIS`, `ESC c`.
    pub(crate) fn reset(&mut self) {
        self.bump_content();
        // The VT100 harness pre-enters the alt screen and expects `RIS` to
        // clear it, not exit.
        let grid = self.shared.grid;
        self.state_mut().reset(grid);
        self.reset_host_state();
    }

    /// Performs a soft reset, `DECSTR`, `CSI ! p`.
    pub(crate) fn soft_reset(&mut self) {
        self.scroll.x = 0;
        // The default scroll region is the full viewport.
        self.scroll.y = self.last_row();
        self.scratch.set(Flags::WRAP_PENDING, false);
        // Soft reset discards the saved cursor.
        self.saved.flags.remove(crate::screen::SavedFlags::CURSOR_SET);
        self.pen = Attrs::DEFAULT;
        self.soft_reset_shared();
        // `DECSTR` also drops the kitty keyboard stack.
        self.keyboard.reset();
        self.char_path = 0;
        self.last_char = None;
        // `DECSTR` resets the pen and the active hyperlink.
        self.pen_hyperlink = None;
    }

    /// Enters the alternate screen, `?47/1047/1049h`.
    pub(crate) fn enter_alt_screen(&mut self, switch: AltScreenSwitch) {
        if self.is_alt() {
            // When already in the alt screen, `?47h` is a no-op and
            // `?1047/1049h` clears the grid. Re-entering must not touch the
            // main screen.
            if switch.contains(AltScreenSwitch::CLEAR) {
                self.bump_content();
                let rows = self.shared.grid.y.max(1);
                let alt = &mut self.alt;
                alt.lines = VecDeque::from(vec![Line::new(); rows]);
                alt.cursor.x = 0;
                alt.cursor.y = 0;
                alt.scroll.x = 0;
                alt.scroll.y = rows.saturating_sub(1);
                alt.scratch.set(Flags::WRAP_PENDING, false);
            }
            return;
        }
        self.bump_content();
        let rows = self.shared.grid.y.max(1);
        // xterm shares the cursor between buffers in viewport coordinates:
        // map the main cursor's viewport row onto the alt grid.
        let viewport_row = self.main.cursor.y.saturating_sub(self.viewport_start());
        if switch.contains(AltScreenSwitch::SAVE) {
            // `CSI ?1049h` saves the cursor, `DECSC` before switching. Save
            // the full `DECSC` state: cursor, `SGR`, charset, `DECSCA`, wrap.
            self.main.save_decsc();
        }
        // The common flip + fresh/keep skeleton.
        let grid = self.shared.grid;
        self.switch_alt(true, switch.contains(AltScreenSwitch::CLEAR), grid);
        let main_cursor_x = self.main.cursor.x;
        let last_col = self.last_col();
        let wrap = self.main.scratch.contains(Flags::WRAP_PENDING);
        let alt = &mut self.alt;
        // `?47h` keeps the persistent grid; ensure it is rows-tall.
        if alt.lines.len() != rows {
            alt.lines = VecDeque::from(vec![Line::new(); rows]);
        }
        alt.cursor.x = clamp_col(main_cursor_x, last_col);
        alt.cursor.y = viewport_row.min(rows.saturating_sub(1));
        alt.scroll.x = 0;
        alt.scroll.y = rows.saturating_sub(1);
        alt.buf.flags.set(TermFlags::ORIGIN, false);
        // The wrap flag is shared across the buffer switch, the alacritty
        // wrapline_alt_toggle fixture depends on it.
        alt.scratch.set(Flags::WRAP_PENDING, wrap);
    }

    pub(crate) fn leave_alt_screen(&mut self, switch: AltScreenSwitch) {
        if !self.is_alt() {
            // Not in the alt screen, `?47l`/`?1049l` without a matching enter: a no-op.
            return;
        }
        self.bump_content();
        // Capture the alt cursor/wrap before dropping the fixed grid.
        let viewport_row = self.alt.cursor.y;
        let alt_x = self.alt.cursor.x;
        let wrap = self.alt.scratch.contains(Flags::WRAP_PENDING);
        let grid = self.shared.grid;
        self.switch_alt(false, switch.contains(AltScreenSwitch::CLEAR), grid);
        // 1049 exit keeps the alt text but drops the images.
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        if switch.contains(AltScreenSwitch::SAVE) {
            self.alt.buf_mut().clear_images();
        }
        self.main.cursor.x = clamp_col(alt_x, self.last_col());
        self.main.cursor.y =
            self.viewport_start().saturating_add(viewport_row).min(self.main.last_line_index());
        self.main.scratch.set(Flags::WRAP_PENDING, wrap);
        if switch.contains(AltScreenSwitch::SAVE) {
            // `CSI ?1049l` restores the full saved cursor state, `DECRC`:
            // position, origin, `SGR`, charset, `DECSCA`, and wrap.
            self.main.cursor.x = clamp_col(self.main.saved.cursor.x, self.last_col());
            self.main.cursor.y = self.main.saved.cursor.y.min(self.main.last_line_index());
            self.main.restore_decsc();
        }
    }
}
