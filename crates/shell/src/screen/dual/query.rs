// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The screen shared-query methods.

use super::*;

impl<S: State, T> Screen<S, T> {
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

    /// Computes the `DECRQSS` reply value for a queried setting.
    #[must_use]
    pub fn decrqss(&self, setting: &[u8], grid: Grid, palette: &[u32]) -> (bool, CompactString) {
        self.state().decrqss_value(setting, grid, palette)
    }

    /// Builds the `DECRQSS` reply, `DCS $ q ... st` for a setting query.
    #[must_use]
    pub fn decrqss_reply(&self, setting: &[u8]) -> CompactString {
        let grid = self.shared.grid;
        let entries = self.active_palette().entries();
        let (valid, value) = self.decrqss(setting, grid, entries);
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
}
