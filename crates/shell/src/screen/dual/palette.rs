// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The screen shared-palette methods.

use super::*;

impl<S: State, T> Screen<S, T> {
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
}
