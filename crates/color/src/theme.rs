// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal theme/color types.

use alloc::sync::Arc;

use vtty::u32_to_array;

use super::palette::Palette;

/// A foreground/background pair, generic over the color representation.
///
/// `Colors<u32>` is a resolved pair of packed `0xRRGGBBAA`. `Colors<Option<u32>>`
/// is an optional override for the selection highlight `OSC 17`/`OSC 19` and
/// the themed defaults `OSC 10`/`OSC 11`, where `None` falls back to the engine
/// default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colors<T> {
    /// The foreground color.
    pub fg: T,
    /// The background color.
    pub bg: T,
}

/// A resolved foreground/background pair, packed `0xRRGGBBAA`.
pub type ColorPair = Colors<u32>;

impl<T> Colors<T> {
    /// Constructs a pair from a foreground and background.
    #[must_use]
    pub const fn new(fg: T, bg: T) -> Self {
        Self { fg, bg }
    }
}

/// The three terminal default colors.
///
/// `SGR 39` foreground, `SGR 49` background, and the `OSC 12` cursor color.
#[derive(Clone, Copy, Debug)]
pub struct Defaults {
    /// The default foreground, set by `SGR 39`.
    pub fg: u32,
    /// The default background, set by `SGR 49`.
    pub bg: u32,
    /// The default cursor color, set by `OSC 12`. Falls back to [`Self::fg`].
    pub cursor: u32,
}

impl Default for Defaults {
    /// Returns the power-on defaults, the dark-on-cream engine theme.
    ///
    /// The raw [`Self::fg`]/[`Self::bg`] always match what the renderer draws.
    #[inline]
    fn default() -> Self {
        let fg = super::base16::DEFAULT_FG;
        Self { fg, bg: super::base16::DEFAULT_BG, cursor: fg }
    }
}

/// The shared color state.
///
/// Holds the baked palette, the three defaults, the selection highlight,
/// and the host-detected scheme.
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
    /// The default palette, the baked xterm-256 plus defaults.
    ///
    /// Shared via `Arc`. Each buffer keeps an optional themed [`Palette`]
    /// override.
    pub palette: Arc<Palette>,
    /// The three default colors, fg, bg, and cursor, packed 0xRRGGBBAA.
    pub defaults: Defaults,
    /// The selection highlight colors, `OSC 17` fg and `OSC 19` bg.
    pub highlight: Colors<Option<u32>>,
    /// The host-reported color scheme.
    ///
    /// `Some(1)` dark, `Some(2)` light. `None` until reported, then derived
    /// from the default background luminance.
    pub detected_scheme: Option<u8>,
}

impl Default for Theme {
    #[inline]
    fn default() -> Self {
        Self {
            palette: Arc::new(Palette::default()),
            defaults: Defaults::default(),
            highlight: Colors::default(),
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

/// Returns the effective color scheme, `1` dark and `2` light.
///
/// Host-reported when set, else derived from the default
/// background's relative luminance.
#[must_use]
pub const fn color_scheme(detected: Option<u8>, default_bg: u32) -> u8 {
    match detected {
        Some(scheme) => scheme,
        None => {
            let [r, g, b] = u32_to_array(default_bg);
            // sRGB relative luminance, Rec. 709 weights, scaled by 10000 so
            // integer arithmetic avoids the float division.
            let lum = 2126 * r as u32 + 7152 * g as u32 + 722 * b as u32;
            // Half the max scaled luminance, about 0.5. Dark below, light above.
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
