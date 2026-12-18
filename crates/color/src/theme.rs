// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal theme/color types.

use alloc::sync::Arc;

use vtty::u32_to_array;

use super::palette::Palette;

/// The selection highlight colors (`OSC 17` fg / `OSC 19` bg). Generic
/// over the color representation; the screen shell uses `u32` (raw 0xRRGGBBAA).
#[derive(Clone, Copy, Debug, Default)]
pub struct Highlight<T = u32> {
    /// The selection foreground (`OSC 17`).
    pub fg: Option<T>,
    /// The selection background (`OSC 19`).
    pub bg: Option<T>,
}

/// The three terminal default colors — `SGR 39` foreground, `SGR 49`
/// background and the `OSC 12` cursor color — generic over the
/// color representation.
#[derive(Clone, Copy, Debug)]
pub struct Defaults<T> {
    /// The default foreground (`SGR 39`).
    pub fg: T,
    /// The default background (`SGR 49`).
    pub bg: T,
    /// The default cursor color (`OSC 12`), defaults to [`Self::fg`].
    pub cursor: T,
}

impl Default for Defaults<u32> {
    /// Returns the power-on defaults (the engine theme, dark on cream), so
    /// the raw [`Self::fg`]/[`Self::bg`] always match what the renderer draws.
    #[inline]
    fn default() -> Self {
        let fg = super::base16::DEFAULT_FG;
        Self { fg, bg: super::base16::DEFAULT_BG, cursor: fg }
    }
}

/// The shared color state (the baked palette, the three defaults,
/// the selection highlight and the host-detected scheme).
///
/// # Examples
///
/// ```
/// use jetfish_color::Theme;
///
/// let theme = Theme::default();
/// assert_eq!(theme.detected_scheme, None);
/// ```
#[derive(Clone, Debug)]
pub struct Theme {
    /// The default palette (baked xterm-256 + defaults). Shared via `Arc`;
    /// each buffer keeps an optional themed override ([`Palette`]).
    pub palette: Arc<Palette>,
    /// The three default colors (fg/bg/cursor), raw 0xRRGGBBAA.
    pub defaults: Defaults<u32>,
    /// The selection highlight colors (`OSC 17` fg / `OSC 19` bg).
    pub highlight: Highlight<u32>,
    /// The host-reported color scheme (`Some(1)` dark, `Some(2)` light);
    /// `None` until reported, then derived from the default
    /// background luminance.
    pub detected_scheme: Option<u8>,
}

impl Default for Theme {
    #[inline]
    fn default() -> Self {
        Self {
            palette: Arc::new(Palette::default()),
            defaults: Defaults::default(),
            highlight: Highlight::default(),
            detected_scheme: None,
        }
    }
}

impl Theme {
    /// Creates a themed instance from the resolved 16 ANSI colors + defaults.
    #[must_use]
    pub fn themed(
        ansi: &[u32; 16],
        foreground: Option<u32>,
        background: Option<u32>,
        cursor: Option<u32>,
        selection: Option<u32>,
        selection_text: Option<u32>,
    ) -> Self {
        let mut theme = Self::default();
        let mut palette = theme.palette.as_ref().clone();
        palette.set_ansi(ansi);
        palette.set_default_fg(foreground);
        palette.set_default_bg(background);
        theme.palette = Arc::new(palette);
        if let Some(v) = foreground {
            theme.defaults.fg = v;
        }
        if let Some(v) = background {
            theme.defaults.bg = v;
        }
        if let Some(v) = cursor {
            theme.defaults.cursor = v;
        }
        theme.highlight.fg = selection_text;
        theme.highlight.bg = selection;
        theme
    }
}

/// Returns the effective color scheme (`1` dark, `2` light).
///
/// Host-reported when set, else derived from the default
/// background's relative luminance.
#[must_use]
pub const fn color_scheme(detected: Option<u8>, default_bg: u32) -> u8 {
    match detected {
        Some(scheme) => scheme,
        None => {
            let [r, g, b] = u32_to_array(default_bg);
            // sRGB relative luminance (Rec. 709 weights) scaled by 10000: integer
            // arithmetic avoids the float division.
            let lum = 2126 * r as u32 + 7152 * g as u32 + 722 * b as u32;
            // Half the max scaled luminance (~0.5): dark below, light above.
            if lum < 1_280_000 { 1 } else { 2 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_scheme_prefers_host_when_reported() {
        assert_eq!(color_scheme(Some(1), 0x000000ff), 1);
        assert_eq!(color_scheme(Some(2), 0xffffffff), 2);
    }

    #[test]
    fn color_scheme_derives_from_luminance() {
        assert_eq!(color_scheme(None, 0x000000ff), 1, "near-black is dark");
        assert_eq!(color_scheme(None, 0xfffcf0ff), 2, "cream is light");
    }
}
