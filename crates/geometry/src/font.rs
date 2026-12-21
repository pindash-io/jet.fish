// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Resolved font metrics passed to shaping and rasterization.

use compact_str::CompactString;
#[cfg(feature = "serde")]
use serde::Deserialize;

/// The emoji presentation style.
///
/// This is the CSS [`font-variant-emoji`] property.
///
/// [`font-variant-emoji`]: <https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Properties/font-variant-emoji>
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum EmojiPresentationStyle {
    /// Color emoji.
    #[default]
    Emoji,
    /// Monochrome outline.
    Text,
}

/// The resolved font parameters the shaping/rasterization layers need.
///
/// # Examples
///
/// ```
/// use jetfish_geometry::Font;
///
/// let font = Font { size: 14.0, ..Default::default() };
/// assert_eq!(font.size, 14.0);
/// ```
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Font {
    /// The base font size in logical pixels.
    pub size: f32,
    /// The line height relative to the font size.
    pub line_height: f32,
    /// The regular font weight.
    ///
    /// Defaults to `400`.
    pub weight: f32,
    /// The bold font weight.
    ///
    /// Defaults to `700`.
    pub bold_weight: f32,
    /// The physical-to-logical pixel scale, 2.0 on `HiDPI`.
    pub scale_factor: f32,
    /// The primary font family name.
    ///
    /// `None` auto-discovers the OS monospace.
    pub family: Option<CompactString>,
    /// The OpenType ligatures + contextual alternates.
    pub ligatures: bool,
    /// The emoji presentation style.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "de_or_default"))]
    pub emoji_presentation: EmojiPresentationStyle,
}

impl Font {
    /// The compiled default font metrics.
    pub const DEFAULT: Self = Self {
        size: 14.0,
        line_height: 1.2,
        weight: 400.0,
        bold_weight: 700.0,
        scale_factor: 2.0,
        family: None,
        ligatures: true,
        emoji_presentation: EmojiPresentationStyle::Emoji,
    };
}

impl Default for Font {
    #[inline]
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Deserializes `T`, falling back to `T::default()` on error.
#[cfg(feature = "serde")]
fn de_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    T::deserialize(deserializer).or_else(|_| Ok(T::default()))
}
