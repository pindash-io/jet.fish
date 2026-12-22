// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The screen shared-reset methods.

use super::*;

impl<S: State, T> Screen<S, T> {
    /// Queues a `CSI 8;rows;cols t` resize request for the host.
    pub const fn request_resize(&mut self, rows: usize, cols: usize) {
        self.shared.pending_resize = Some(Grid::new(cols, rows));
    }

    /// Switches to/from the alternate buffer, `DEC 47/1047/1049`.
    ///
    /// `clear` for `?1047/1049`, fresh each time, persistent for `?47`.
    pub fn switch_alt(&mut self, on: bool, clear: bool, grid: Grid) {
        if clear {
            self.alt = S::fresh(grid);
        }
        self.alt_active = on;
    }

    /// Resizes both buffers to `rows`, main keeps scrollback, alt is fixed.
    pub fn resize(&mut self, rows: usize) {
        self.main.resize_main(rows);
        self.alt.resize_alt(rows);
    }

    /// Sets the cell size in whole pixels, `.x` width, `.y` height,
    /// for `CSI 14/16/18 t` replies and `DEC 1016` pixel mouse.
    pub fn set_cell_size(&mut self, w: usize, h: usize) {
        self.shared.cell = USizeVec2::new(w.max(1), h.max(1));
    }

    /// Resets both buffers to power-on and leave the alternate screen.
    pub fn reset_all(&mut self, grid: Grid) {
        self.alt_active = false;
        self.main.reset(grid);
        self.alt.reset(grid);
    }

    /// `DECSTR`, `CSI ! p` shared state.
    ///
    /// Modes, mouse, charset, margins, image parsers. Each screen resets
    /// its own cursor, region, and pen.
    pub fn soft_reset_shared(&mut self) {
        {
            let buf = self.state_mut().buf_mut();
            buf.flags.set(TermFlags::CURSOR_KEYS, false);
            buf.flags.set(TermFlags::KEYPAD_KEYS, false);
            buf.flags.set(TermFlags::BACKARROW_KEY_MODE, false);
            buf.flags.set(TermFlags::NUMLOCK, false);
            buf.flags.set(TermFlags::WRAPAROUND, true);
            buf.flags.set(TermFlags::INSERT, false);
            buf.flags.set(TermFlags::LINEFEED, false);
            buf.flags.set(TermFlags::CURSOR_VISIBLE, true);
            buf.flags.set(TermFlags::CURSOR_BLINK, true);
            buf.flags.set(TermFlags::ORIGIN, false);
            buf.flags.set(TermFlags::REVERSE_COLORS, false);
            buf.flags.set(TermFlags::REVERSE_WRAP, false);
            buf.flags.set(TermFlags::REVERSE_WRAP_EXTENDED, false);
            buf.flags.set(TermFlags::COLOR_SCHEME_UPDATES, false);
            buf.flags.set(TermFlags::BRACKETED_PASTE, false);
            buf.flags.remove(TermFlags::VI);
            buf.flags.set(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN, false);
            buf.modify_other_keys = 0;
            buf.scs = Scs::ascii();
            buf.cursor_shape = CursorStyle::Block;
        }
        self.reset_left_right_margin();
        self.state_mut().mouse_mut().soft_reset();
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        self.shared.image.parsers.clear();
    }

    /// Clears the displayed image.
    #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
    pub fn clear_image(&mut self) {
        self.state_mut().buf_mut().clear_images();
    }

    /// Resets the `DECSLRM` margins to the full viewport width.
    pub fn reset_left_right_margin(&mut self) {
        let right = self.shared.grid.x.max(1).saturating_sub(1);
        let buf = self.state_mut().buf_mut();
        buf.margin.x = 0;
        buf.margin.y = right;
    }

    /// Applies a `DECSCUSR` command, `CSI Ps sp q`: sets the shape, ignoring
    /// unsupported codes, and tracks the `DEC 12` blink flag on the buffer.
    pub fn apply_cursor_shape(&mut self, param: i32) {
        let buf = self.state_mut().buf_mut();
        let shape = CursorStyle::from_decscusr(param);
        if shape != CursorStyle::None {
            buf.cursor_shape = shape;
        }
        if let Some(blink) = CursorStyle::decscusr_blink(param) {
            buf.flags.set(TermFlags::CURSOR_BLINK, blink);
        }
    }

    /// Resets the per-screen host-facing state.
    ///
    /// Clipboard, notification, window title, mouse cursor, palette, and
    /// the scrollback-erase flag.
    pub fn reset_host_state(&mut self) {
        self.shared.clipboard.payload = None;
        self.shared.clipboard.pending_query = None;
        self.shared.notification = None;
        self.shared.window_title.title = None;
        self.shared.window_title.stack.clear();
        self.shared.mouse_cursor = None;
        *self.active_palette_mut() = Palette::default();
        self.shared.theme.defaults.cursor = self.shared.theme.defaults.fg;
        self.shared.scrollback_erased = true;
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        self.shared.image.parsers.clear();
    }

    /// Returns the queued `CSI 8;rows;cols t` resize request, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_requested_resize(&mut self) -> Option<Grid> {
        self.shared.pending_resize.take()
    }
}
