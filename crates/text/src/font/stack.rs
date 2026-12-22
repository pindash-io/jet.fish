// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal font stack.

use alloc::vec::Vec;

use jetfish_geometry::{EmojiPresentationStyle, Font};
use parley::FontFamilyName;
use parley::fontique::GenericFamily;

use super::FontManager;

/// The color/emoji family.
pub(crate) const EMOJI_FAMILY: &str = cfg_select! {
    target_os = "macos" => "Apple Color Emoji",
    _ => "Noto Color Emoji",
};

/// The symbol fallback family.
pub(crate) const SYMBOL_FAMILY: &str = cfg_select! {
    target_os = "macos" => "Menlo",
    _ => "",
};

/// The Mahjong-tile and playing-card family, U+1F000-U+1F0FF; `Apple Symbols`
/// on macOS.
pub(crate) const MAHJONG_FAMILY: &str = cfg_select! {
    target_os = "macos" => "Apple Symbols",
    _ => "",
};

/// The legacy mono faces, preferred over the generic system fallback.
pub(super) const LEGACY_MONO_FACES: &[&str] = cfg_select! {
    target_os = "macos" => &["Menlo", "Monaco"],
    _ => &[],
};

impl FontManager {
    /// Returns the mono fallback order: the primary, the legacy mono faces,
    /// then generic monospace. No emoji or symbol fallback, unlike
    /// [`Self::font_families`].
    pub(super) fn mono_families(primary: Option<&str>) -> impl Iterator<Item = FontFamilyName<'_>> {
        primary
            .into_iter()
            .chain(LEGACY_MONO_FACES.iter().copied())
            .map(FontFamilyName::named)
            .chain(core::iter::once(FontFamilyName::Generic(GenericFamily::Monospace)))
    }

    /// Builds the fallback stack: primary mono, emoji, symbol, generic mono,
    /// math. Emoji presentation puts the color family first, text presentation
    /// last.
    #[must_use]
    pub fn font_families(font: &Font) -> Vec<FontFamilyName<'_>> {
        let mut families = Vec::new();
        if let Some(name) = font.family.as_deref() {
            families.push(FontFamilyName::named(name));
        } else {
            // Auto-discover: generic monospace first, so ASCII resolves to one
            // mono face.
            families.push(FontFamilyName::Generic(GenericFamily::Monospace));
        }
        let color_emoji = font.emoji_presentation == EmojiPresentationStyle::Emoji;
        if color_emoji {
            families.push(FontFamilyName::named(EMOJI_FAMILY));
        }
        if !SYMBOL_FAMILY.is_empty() {
            families.push(FontFamilyName::named(SYMBOL_FAMILY));
        }
        // The legacy mono faces cover the DEC Special Graphics glyphs the
        // others miss.
        families.extend(LEGACY_MONO_FACES.iter().map(|&face| FontFamilyName::named(face)));
        // Keep Apple Symbols after the mono faces.
        if !MAHJONG_FAMILY.is_empty() {
            families.push(FontFamilyName::named(MAHJONG_FAMILY));
        }
        families.push(FontFamilyName::Generic(GenericFamily::Monospace));
        // The system UI font covers rare Latin-script blocks the mono and
        // symbol faces miss.
        families.push(FontFamilyName::Generic(GenericFamily::SystemUi));
        families.push(FontFamilyName::Generic(GenericFamily::Math));
        if !color_emoji {
            families.push(FontFamilyName::named(EMOJI_FAMILY));
        }
        families
    }

    /// Returns [`Self::font_families`] for the compiled defaults.
    #[must_use]
    pub fn default_font_families() -> Vec<FontFamilyName<'static>> {
        static DEFAULT: Font = Font::DEFAULT;
        Self::font_families(&DEFAULT)
    }
}
