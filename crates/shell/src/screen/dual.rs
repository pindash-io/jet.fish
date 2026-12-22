// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Main and alternate buffer shell.
//!
//! `Screen<S, T>` holds a main and an alternate buffer and derefs to the
//! active one.

use alloc::sync::Arc;
use alloc::vec::Vec;

use compact_str::CompactString;
use glam::USizeVec2;
use jetfish_color::{Defaults, Palette, color_scheme};
use jetfish_command::{
    ColorCommand, KittyColorOp, Osc52, QueryContext, color_scheme_report, color_stack_report,
    decrqm_status, is_permanently_reset, kitty_color_apply, termcap_reply,
};
use jetfish_geometry::Grid;
use jetfish_protocol::{Activity, Progress, hex_decode};
use vtty::{CursorStyle, ProgramStatus, Scs, TermFlags};

use super::color::{apply_color_shared, materialize_palette};
use super::input::TermInput;
use super::state::State;
use crate::{ScreenShared, TerminalInfo};

/// The main and alternate buffers plus the active flag.
///
/// `Deref` routes field access to the active buffer.
#[derive(Debug)]
pub struct Screen<S: State, T = ()> {
    /// The normal, main buffer.
    pub main: S,
    /// The alternate buffer, `CSI ?47/1047/1049h`.
    pub alt: S,
    /// Returns `true` if the alternate buffer is active.
    pub alt_active: bool,
    /// The shared per-screen state, palette, dimensions, title, clipboard, and
    /// PTY, plus the screen-specific extension `T`.
    pub shared: ScreenShared<T>,
}

impl<S: State, T: Default> Screen<S, T> {
    /// Creates a screen with two fresh buffers and the default identity.
    #[must_use]
    pub fn new(grid: Grid) -> Self {
        Self::with_info(grid, TerminalInfo::default())
    }

    /// Creates a screen with two fresh buffers and the given identity.
    #[must_use]
    pub fn with_info(grid: Grid, info: TerminalInfo) -> Self {
        Self {
            main: S::fresh(grid),
            alt: S::fresh(grid),
            alt_active: false,
            shared: ScreenShared::with_info(grid, info),
        }
    }
}

impl<S: State, T> Screen<S, T> {
    /// Returns the active buffer.
    #[must_use]
    #[inline]
    pub const fn state(&self) -> &S {
        if self.alt_active { &self.alt } else { &self.main }
    }

    /// Returns mutable access to the active buffer.
    #[inline]
    pub const fn state_mut(&mut self) -> &mut S {
        if self.alt_active { &mut self.alt } else { &mut self.main }
    }

    /// Returns `true` if the alternate buffer is active.
    #[must_use]
    #[inline]
    pub const fn is_alt(&self) -> bool {
        self.alt_active
    }

    /// Returns `true` if `mode` is set, `DECRQM`'s backing query.
    ///
    /// Mouse tracking, the alt-screen switch and every simple DEC mode
    /// resolve in one order here.
    #[must_use]
    #[inline]
    pub fn mode_state(&self, mode: TermFlags) -> bool {
        if mode.is_empty() {
            return false; // TermFlags::NONE
        }
        if let Some(state) = self.state().mouse().mode_state(mode) {
            return state;
        }

        const ALT_SCREEN: TermFlags = TermFlags::ALT_SCREEN
            .union(TermFlags::ALT_SCREEN_1047)
            .union(TermFlags::ALT_SCREEN_1049);
        if mode.intersects(ALT_SCREEN) {
            return self.alt_active;
        }
        self.state().buf().flags.contains(mode)
    }

    /// Returns the `DECRQM` Pm value for a mode query, `CSI Ps$p` / `CSI ?Ps$p`.
    ///
    /// - `0` = not recognized.
    /// - `1` = set.
    /// - `2` = reset.
    /// - `4` = permanently reset.
    #[must_use]
    #[inline]
    pub fn decrqm_state(&self, param: i32, private: bool) -> u8 {
        // Modes xterm recognizes but can never set report as permanently
        // reset, `ECMA-48` editorial + `DECHCCM`.
        if is_permanently_reset(param, private) {
            return 4;
        }
        let mode = TermFlags::from_mode_code(param, private);
        decrqm_status(mode, self.mode_state(mode))
    }

    /// Returns the effective palette.
    ///
    /// Active buffer's themed override, else the shared theme default.
    #[must_use]
    #[inline]
    pub fn active_palette(&self) -> &Palette {
        match self.state().palette_ref() {
            Some(palette) => palette,
            None => self.shared.theme.palette.as_ref(),
        }
    }

    /// Returns mutable access to the active buffer's themed palette,
    /// materializing a copy of the shared default on first mutation.
    ///
    /// # Panics
    ///
    /// Panics if the palette is still absent after materializing it.
    #[inline]
    pub fn active_palette_mut(&mut self) -> &mut Palette {
        let Self { main, alt, alt_active, shared } = self;
        let state = if *alt_active { alt } else { main };
        materialize_palette(state, &shared.theme.palette);
        state.palette().as_mut().expect("palette just materialized")
    }

    /// Applies an `OSC` color command, `4` / `10-19` / `104` / `110-119`, to
    /// the active palette override and the shared theme, never the concrete
    /// text storage.
    ///
    /// # Panics
    ///
    /// Panics if the palette is still absent after materializing it.
    pub fn apply_color(&mut self, c: ColorCommand) {
        let Self { main, alt, alt_active, shared } = self;
        let state = if *alt_active { alt } else { main };
        materialize_palette(state, &shared.theme.palette);
        apply_color_shared(
            state.palette().as_mut().expect("materialized above"),
            &mut shared.theme.defaults,
            &mut shared.theme.highlight,
            c,
        );
    }

    /// Applies an `OSC 21`, kitty color protocol payload: the `Set`/`Reset` ops,
    /// and a reply to the `Query` ops.
    ///
    /// # Panics
    ///
    /// Panics if the palette is still absent after materializing it.
    pub fn apply_kitty_color(&mut self, ops: &[KittyColorOp]) {
        let reply = {
            let Self { main, alt, alt_active, shared } = self;
            let state = if *alt_active { alt } else { main };
            materialize_palette(state, &shared.theme.palette);
            kitty_color_apply(
                state.palette().as_mut().expect("materialized above"),
                &mut shared.theme.defaults,
                &mut shared.theme.highlight,
                ops,
            )
        };
        let Some(reply) = reply else {
            return;
        };
        self.push_reply(reply.as_bytes());
    }

    /// Returns the `OSC 17` selection highlight foreground color, if set.
    #[must_use]
    #[inline]
    pub const fn highlight_fg(&self) -> Option<u32> {
        self.shared.theme.highlight.fg
    }

    /// Returns the `OSC 19` selection highlight background color, if set.
    #[must_use]
    #[inline]
    pub const fn highlight_bg(&self) -> Option<u32> {
        self.shared.theme.highlight.bg
    }

    /// Regenerates the 256-color palette from the current base16 theme when
    /// the host has palette generation enabled.
    pub fn regenerate_palette(&mut self, harmonious: bool) {
        let Some(palette) = Arc::get_mut(&mut self.shared.theme.palette) else {
            return;
        };
        palette.regenerate_from_theme(harmonious);
    }

    /// Sets the `XTITLEMODES` encoding mode, `CSI > Ps t`.
    pub const fn set_title_mode(&mut self, mode: u8) {
        self.shared.window_title.mode = mode;
    }

    /// Sets the window/icon title, `OSC 0/1/2`, hex-decoding it under
    /// `XTITLEMODES` mode 0.
    ///
    /// A plain title stores as-is, skipping the decode/re-encode.
    pub fn set_title(&mut self, title: CompactString) {
        let bytes = title.as_bytes();
        self.shared.window_title.title = Some(
            if self.shared.window_title.mode == 0
                && bytes.len().is_multiple_of(2)
                && bytes.iter().all(u8::is_ascii_hexdigit)
            {
                CompactString::from_utf8_lossy(&hex_decode(bytes))
            } else {
                title
            },
        );
    }

    /// Pushes the current title onto the `CSI 22 t` stack.
    pub fn push_title(&mut self) {
        let Some(t) = self.shared.window_title.title.clone() else {
            return;
        };
        self.shared.window_title.stack.push(t);
    }

    /// Pops and restores the title, `CSI 23 t`.
    pub fn pop_title(&mut self) {
        self.shared.window_title.title = self.shared.window_title.stack.pop();
    }

    /// Queues a desktop notification, `OSC 9` / `OSC 777` `notify`.
    pub fn notify(&mut self, message: CompactString) {
        self.shared.notification = Some(message);
    }

    /// Queues a titled desktop notification, `OSC 99`.
    pub fn notify_full(&mut self, title: Option<CompactString>, body: Option<CompactString>) {
        let message = match (title.filter(|s| !s.is_empty()), body.filter(|s| !s.is_empty())) {
            (Some(mut t), Some(b)) => {
                t.push_str(": ");
                t.push_str(&b);
                t
            }
            (Some(t), None) => t,
            (None, Some(b)) => b,
            _ => return,
        };
        self.shared.notification = Some(message);
    }

    /// Stores an `OSC 52` clipboard payload, base64 bytes.
    pub fn set_clipboard(&mut self, payload: &[u8]) {
        self.shared.clipboard.payload = Some(payload.to_vec());
    }

    /// Queues an `OSC 22` mouse-cursor icon name.
    pub fn set_mouse_cursor(&mut self, name: CompactString) {
        self.shared.mouse_cursor = Some(name);
    }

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

    /// Computes the `DECRQSS` reply value for a queried setting.
    #[must_use]
    pub fn decrqss(&self, setting: &[u8], grid: Grid, palette: &[u32]) -> (bool, CompactString) {
        self.state().decrqss_value(setting, grid, palette)
    }

    /// Builds the `DECRQSS` reply, `DCS $ q ... st` for a setting query.
    #[must_use]
    pub fn decrqss_reply(&self, setting: &[u8]) -> CompactString {
        let grid = self.shared.grid;
        let entries: Vec<u32> = self.active_palette().entries().to_vec();
        let (valid, value) = self.decrqss(setting, grid, &entries);
        vtty::Reply::decrqss(valid, &value)
    }

    /// Builds the `XTGETTCAP` reply for a termcap query.
    #[must_use]
    pub fn termcap_reply(&self, cap: &[u8]) -> CompactString {
        termcap_reply(
            cap,
            self.shared.grid.x,
            self.shared.grid.y,
            self.shared.info.name,
            self.shared.info.os,
        )
    }

    /// Emits a `DECRQM` reply, `CSI Ps$p` or `CSI ?Ps$p`.
    pub fn reply_decrqm(&mut self, param: i32, private: bool) {
        let state = self.decrqm_state(param, private);
        let reply = vtty::Reply::decrqm(param, private, state);
        self.push_reply(reply.as_bytes());
    }

    /// Emits a `DECRQSS` reply through the reply transport.
    pub fn reply_decrqss(&mut self, setting: &[u8]) {
        let reply = self.decrqss_reply(setting);
        self.push_reply(reply.as_bytes());
    }

    /// Emits an `XTGETTCAP` reply through the reply transport.
    pub fn reply_termcap(&mut self, cap: &[u8]) {
        let reply = self.termcap_reply(cap);
        self.push_reply(reply.as_bytes());
    }

    /// Emits the `XTPOPCOLORS` color-stack depth report, `OSC 4` style, `CSI #Q`
    /// count, through the reply transport.
    pub fn reply_color_stack_report(&mut self) {
        let len = self.state().buf().color_stack.len();
        self.push_reply(color_stack_report(len).as_bytes());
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

    /// Clears the displayed image, Sixel / kitty / iTerm2 so a later `ED` repaint
    /// starts clean. The kitty upload cache survives an erase. `a=d` deletes it.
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
        let shape = CursorStyle::from_decscusr(param);
        if shape != CursorStyle::None {
            self.state_mut().buf_mut().cursor_shape = shape;
        }
        let Some(blink) = CursorStyle::decscusr_blink(param) else {
            return;
        };
        self.state_mut().buf_mut().flags.set(TermFlags::CURSOR_BLINK, blink);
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

    /// Returns the active buffer's shell activity state, `OSC 133` A/C/D +
    /// `OSC 9;4`.
    #[must_use]
    #[inline]
    pub fn activity(&self) -> Activity {
        self.state().activity()
    }

    /// Returns the active buffer's `OSC 9;4` progress-bar state.
    #[must_use]
    #[inline]
    pub fn progress(&self) -> Progress {
        self.state().progress()
    }

    /// Returns the active buffer's last `OSC 133` exit code, `D;<code>`.
    #[must_use]
    #[inline]
    pub fn shell_exit_code(&self) -> Option<i32> {
        self.state().shell_exit_code()
    }

    /// Returns the active buffer's last `OSC 133` command
    /// line, `C;cmdline_url=...`.
    #[must_use]
    #[inline]
    pub fn shell_cmdline(&self) -> Option<&str> {
        self.state().shell_cmdline()
    }

    /// Returns the `OSC 52` clipboard payload, base64 bytes, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_clipboard(&mut self) -> Option<Vec<u8>> {
        self.shared.clipboard.payload.take()
    }

    /// Returns the queued window title, `OSC 0/1/2`, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_title(&mut self) -> Option<CompactString> {
        self.shared.window_title.title.take()
    }

    /// Returns the current window title, `OSC 0/1/2`, without consuming it.
    #[must_use]
    #[inline]
    pub fn title(&self) -> Option<&str> {
        self.shared.window_title.title.as_deref()
    }

    /// Returns the queued `CSI 8;rows;cols t` resize request, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_requested_resize(&mut self) -> Option<Grid> {
        self.shared.pending_resize.take()
    }

    /// Stores an `OSC 7501` program-status report.
    pub fn set_program_status(&mut self, status: ProgramStatus) {
        self.shared.program_status = Some(status);
    }

    /// Returns the queued desktop notification, `OSC 9` / `OSC 777`, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_notification(&mut self) -> Option<CompactString> {
        self.shared.notification.take()
    }

    /// Returns `true` if a `BEL`, `0x07` arrived since the last
    /// consume, and clear it.
    #[must_use]
    #[inline]
    pub fn take_bell(&mut self) -> bool {
        core::mem::take(&mut self.shared.bell_pending)
    }

    /// Returns the queued `OSC 52` read query selector,
    /// `c`/`p`/`s`, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_clipboard_query(&mut self) -> Option<u8> {
        self.shared.clipboard.pending_query.take()
    }

    /// Queues an `OSC 52` read-query selector, `c`/`p`/`s`.
    pub const fn set_clipboard_query(&mut self, selector: u8) {
        self.shared.clipboard.pending_query = Some(selector);
    }

    /// Records the host-reported scheme, `1` dark and `2` light, and returns
    /// the `CSI ?997;scheme n` report under `DEC 2031`.
    #[must_use]
    pub fn record_color_scheme(&mut self, scheme: u8, tracking: bool) -> Option<CompactString> {
        self.shared.theme.detected_scheme = Some(scheme);
        tracking.then(|| color_scheme_report(scheme))
    }

    /// Returns the effective color scheme, `1` dark and `2` light.
    ///
    /// Host-reported value when set, otherwise derived from
    /// the default background.
    #[must_use]
    #[inline]
    pub fn color_scheme(&self) -> u8 {
        color_scheme(self.shared.theme.detected_scheme, self.default_bg_u32())
    }

    /// Records the host-reported scheme, `1` dark and `2` light, and returns
    /// the `CSI ?997;scheme n` report for the host to write, under `DEC 2031`.
    #[must_use]
    pub fn set_color_scheme(&mut self, scheme: u8) -> Option<CompactString> {
        let tracking = self.state().buf().flags.contains(TermFlags::COLOR_SCHEME_UPDATES);
        self.record_color_scheme(scheme, tracking)
    }

    /// Returns `true` if `DEC 2031` color-scheme tracking is
    /// enabled, `CSI ?2031h`.
    #[must_use]
    #[inline]
    pub fn color_scheme_updates(&self) -> bool {
        self.state().buf().flags.contains(TermFlags::COLOR_SCHEME_UPDATES)
    }

    /// Returns `true` if `DECOM` origin mode is active, `CSI ?6h`.
    #[must_use]
    #[inline]
    pub fn origin_mode(&self) -> bool {
        self.state().buf().flags.contains(TermFlags::ORIGIN)
    }

    /// Returns `true` if `DECSCNM` reverse video is active, `CSI ?5h`.
    #[must_use]
    #[inline]
    pub fn reverse_video(&self) -> bool {
        self.state().buf().flags.contains(TermFlags::REVERSE_COLORS)
    }

    /// `DEC 1004` focus event, `CSI I` or `CSI O` when focus reporting is enabled,
    /// for the host to write on a window focus change.
    #[must_use]
    pub fn report_focus(&self, focused: bool) -> Option<Vec<u8>> {
        self.state().mouse().focus_report(focused).map(<[u8]>::to_vec)
    }

    /// Returns the resolved default foreground as packed RGB, the palette override,
    /// else the theme default.
    #[must_use]
    #[inline]
    pub fn default_fg_u32(&self) -> u32 {
        self.active_palette().default_fg().unwrap_or(self.shared.theme.defaults.fg)
    }

    /// Returns the resolved default background as packed RGB, the palette override,
    /// else the theme default.
    #[must_use]
    #[inline]
    pub fn default_bg_u32(&self) -> u32 {
        self.active_palette().default_bg().unwrap_or(self.shared.theme.defaults.bg)
    }

    /// Builds the [`QueryContext`] for a reply: `cursor`, 1-based
    /// `(row, col)`, and `keyboard_flags` are the only per-storage inputs.
    #[must_use]
    pub fn query_context(&self, cursor: USizeVec2, keyboard_flags: u8) -> QueryContext {
        QueryContext {
            cursor,
            grid: self.shared.grid,
            cell: self.shared.cell,
            modify_other_keys: self.state().buf().modify_other_keys,
            keyboard_flags,
            color_scheme: self.color_scheme(),
            defaults: Defaults {
                fg: self.default_fg_u32(),
                bg: self.default_bg_u32(),
                cursor: self.shared.theme.defaults.cursor,
            },
            terminal_name: self.shared.info.name,
            terminal_version: self.shared.info.version,
        }
    }

    /// Sets the `OSC 52` access policy.
    pub const fn set_osc52(&mut self, policy: Osc52) {
        self.shared.clipboard.policy = policy;
    }

    /// Returns the queued `OSC 22` mouse cursor icon name, consumed once.
    pub const fn take_mouse_cursor(&mut self) -> Option<CompactString> {
        self.shared.mouse_cursor.take()
    }

    /// Queues a host reply in `pending_reply`. The engine flushes it to
    /// the PTY after `advance`, the in-memory harness asserts on it directly.
    pub fn push_reply(&mut self, reply: &[u8]) {
        match &mut self.shared.pending_reply {
            Some(buf) => buf.extend_from_slice(reply),
            None => self.shared.pending_reply = Some(reply.to_vec()),
        }
    }

    /// Takes the queued host reply, if any.
    pub const fn take_pending_reply(&mut self) -> Option<Vec<u8>> {
        self.shared.pending_reply.take()
    }
}

impl<S: State, T> core::ops::Deref for Screen<S, T> {
    type Target = S;

    fn deref(&self) -> &S {
        self.state()
    }
}

impl<S: State, T> core::ops::DerefMut for Screen<S, T> {
    fn deref_mut(&mut self) -> &mut S {
        self.state_mut()
    }
}

impl<S: State, T> TermInput for Screen<S, T> {
    type State = S;

    fn state(&self) -> &S {
        Self::state(self)
    }

    fn grid(&self) -> USizeVec2 {
        self.shared.grid
    }

    fn cell_px(&self) -> USizeVec2 {
        self.shared.cell
    }
}
