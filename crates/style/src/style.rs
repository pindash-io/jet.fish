// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The raw `SGR` state, fg, bg, flags, and underline.

use vtty::{ColorId, DEFAULT_BG_ID, DEFAULT_FG_ID, SgrFlags, UnderlineStyle};

/// The unpacked fg/bg/flags/underline view.
///
/// # Examples
///
/// ```
/// use jetfish_style::Style;
///
/// let style = Style::DEFAULT;
/// assert!(style.flags.is_empty());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    /// The foreground palette id.
    pub fg: ColorId,
    /// The background palette id.
    pub bg: ColorId,
    /// The style flags, bold, underline, inverse, blink, and more.
    pub flags: SgrFlags,
    /// `SGR 4`:0..5 underline style.
    pub underline_style: UnderlineStyle,
    /// `SGR 58` underline color id. `None` uses the foreground.
    pub underline_color: Option<ColorId>,
}

impl Style {
    /// The default style.
    ///
    /// Default fg/bg, no flags, no underline.
    pub const DEFAULT: Self =
        Self::new(DEFAULT_FG_ID, DEFAULT_BG_ID, SgrFlags::empty(), UnderlineStyle::None, None);

    /// Builds a full style view.
    #[must_use]
    #[inline]
    pub const fn new(
        fg: ColorId,
        bg: ColorId,
        flags: SgrFlags,
        underline_style: UnderlineStyle,
        underline_color: Option<ColorId>,
    ) -> Self {
        Self { fg, bg, flags, underline_style, underline_color }
    }

    /// Builds a color-only view, fg, bg, and flags.
    ///
    /// The underline fields are defaulted.
    #[must_use]
    #[inline]
    pub const fn colors(fg: ColorId, bg: ColorId, flags: SgrFlags) -> Self {
        Self::new(fg, bg, flags, UnderlineStyle::None, None)
    }

    /// Sets or clears the style flags in `f`.
    #[must_use]
    #[inline]
    pub const fn set_flags(mut self, f: SgrFlags, on: bool) -> Self {
        self.flags = if on { self.flags.union(f) } else { self.flags.difference(f) };
        self
    }

    /// Sets or clears the style flags in `f`.
    ///
    /// Clearing `underline` also drops its style.
    #[must_use]
    #[inline]
    pub const fn apply_flags(mut self, f: SgrFlags, on: bool) -> Self {
        self = self.set_flags(f, on);
        if !on && f.contains(SgrFlags::UNDERLINE) {
            self.underline_style = UnderlineStyle::None;
        }
        self
    }

    /// Sets the underline style and its `underline` flag.
    ///
    /// Same as [`crate::Attrs::with_underline_style`].
    #[must_use]
    #[inline]
    pub const fn with_underline_style(mut self, style: UnderlineStyle) -> Self {
        self = self.set_flags(SgrFlags::UNDERLINE, !matches!(style, UnderlineStyle::None));
        self.underline_style = style;
        self
    }

    /// Sets the foreground palette id.
    ///
    /// Same as [`crate::Attrs::with_fg`].
    #[must_use]
    #[inline]
    pub const fn with_fg(mut self, fg: ColorId) -> Self {
        self.fg = fg;
        self
    }

    /// Sets the background palette id.
    ///
    /// Same as [`crate::Attrs::with_bg`].
    #[must_use]
    #[inline]
    pub const fn with_bg(mut self, bg: ColorId) -> Self {
        self.bg = bg;
        self
    }

    /// Sets the underline color.
    ///
    /// Same as [`crate::Attrs::with_underline_color`].
    #[must_use]
    #[inline]
    pub const fn with_underline_color(mut self, color: Option<ColorId>) -> Self {
        self.underline_color = color;
        self
    }
}
