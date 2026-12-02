// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The terminal font stack.

use parley::FontFamilyName;
use parley::fontique::GenericFamily;

use jetfish_geometry::Font;

use super::FontManager;

/// The color/emoji family.
///
/// The one macOS and Linux both ship.
pub(crate) const EMOJI_FAMILY: &str = cfg_select! {
    target_os = "macos" => "Apple Color Emoji",
    _ => "Noto Color Emoji",
};

/// The symbol fallback family; only macOS has a usable one.
pub(crate) const SYMBOL_FAMILY: &str = cfg_select! {
    target_os = "macos" => "Menlo",
    _ => "",
};

/// Legacy mono faces, preferred over the generic system fallback.
pub(super) const LEGACY_MONO_FACES: &[&str] = cfg_select! {
    target_os = "macos" => &["Menlo", "Monaco"],
    _ => &[],
};

impl FontManager {
    /// The families the mono font is chosen from.
    ///
    /// The primary, the legacy mono faces, then generic monospace. Not
    /// [`Self::font_families`].
    pub(super) fn mono_families(primary: Option<&str>) -> impl Iterator<Item = FontFamilyName<'_>> {
        primary
            .into_iter()
            .chain(LEGACY_MONO_FACES.iter().copied())
            .map(FontFamilyName::named)
            .chain(std::iter::once(FontFamilyName::Generic(
                GenericFamily::Monospace,
            )))
    }

    /// The terminal font stack.
    ///
    /// Primary mono, emoji, symbol (macOS only), generic mono, math.
    /// `text_emoji_outline` puts the emoji family last.
    #[must_use]
    pub fn font_families(font: &Font) -> Vec<FontFamilyName<'_>> {
        let mut families = Vec::new();
        if let Some(name) = font.family.as_deref() {
            families.push(FontFamilyName::named(name));
        }
        let outline_first = font.text_emoji_outline;
        if !outline_first {
            families.push(FontFamilyName::named(EMOJI_FAMILY));
        }
        if !SYMBOL_FAMILY.is_empty() {
            families.push(FontFamilyName::named(SYMBOL_FAMILY));
        }
        families.push(FontFamilyName::Generic(GenericFamily::Monospace));
        families.push(FontFamilyName::Generic(GenericFamily::Math));
        if outline_first {
            families.push(FontFamilyName::named(EMOJI_FAMILY));
        }
        families
    }

    /// [`Self::font_families`] for the compiled defaults: no primary family,
    /// color emoji before generic mono.
    #[must_use]
    pub fn default_font_families() -> Vec<FontFamilyName<'static>> {
        static DEFAULT: Font = Font::DEFAULT;
        Self::font_families(&DEFAULT)
    }
}
