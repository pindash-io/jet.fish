// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Application configuration and its config.toml loading.
//!
//! Compiled constants and the `~/.config/jetfish/config.toml` format, which
//! `$JETFISH_CONFIG` overrides. Every key is optional. Absent keys keep the
//! default.
//!
//! # Features
//!
//! - `serde`, enabled by default, `config.toml` loading, `Config::load` and
//!   the `Deserialize` impls.
//! - `std`, enabled by default, the config path, file loading, and theme
//!   resolution. Disable for a `no_std` build of the compiled constants.
//!
//! # Examples
//!
//! [`Config::default`] is a working config:
//!
//! ```
//! use jetfish_config::Config;
//!
//! let config = Config::default();
//! assert!(!config.bold_is_bright);
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
#![cfg_attr(not(feature = "std"), no_std)]
extern crate alloc;

#[cfg(feature = "std")]
use std::path::PathBuf;

#[cfg(feature = "std")]
mod paths;
mod theme;
mod window;

pub use jetfish_geometry::Font;
pub use jetfish_protocol::Debounce;
#[cfg(feature = "std")]
pub use paths::{theme_dirs, user_themes_dir};
pub use theme::ThemeConfig;
pub use window::Window;

/// The scale factor from points to logical pixels.
///
/// macOS 72 DPI = `1:1`, elsewhere `96/72`. The engine multiplies by the window
/// scale factor for physical px.
pub const POINT_TO_PX: f32 = cfg_select! {
    target_vendor = "apple" => 1.0,
    _ => 96.0 / 72.0,
};

/// The user config.
///
/// Raw `config.toml` file shape with compiled defaults.
#[derive(Default, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Config {
    /// The color theme, a named theme and/or inline colors.
    pub theme: ThemeConfig,
    /// The font settings.
    pub font: Font,
    /// The window appearance.
    pub window: Window,
    /// The input/layout debounce knobs.
    pub debounce: Debounce,
    /// `SGR 1`, bold, maps the 8 normal ANSI fg colors to their bright half.
    ///
    /// The legacy xterm "bold-is-bright" behavior. Disabled by default.
    pub bold_is_bright: bool,
}

impl Config {
    /// Returns the config path.
    ///
    /// `$JETFISH_CONFIG`, else `~/.config/jetfish/config.toml`.
    #[cfg(feature = "std")]
    #[must_use]
    pub fn path() -> PathBuf {
        if let Ok(p) = std::env::var("JETFISH_CONFIG") {
            return PathBuf::from(p);
        }
        paths::config_base_dir().join("config.toml")
    }

    /// Loads the config.
    #[cfg(all(feature = "serde", feature = "std"))]
    #[must_use]
    pub fn load() -> Self {
        let path = Self::path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        Self::from_toml(&text)
    }

    /// Parses the config TOML tolerantly.
    #[cfg(feature = "serde")]
    fn from_toml(text: &str) -> Self {
        let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
            return Self::default();
        };
        Self {
            theme: section(&doc, "theme"),
            font: section(&doc, "font"),
            window: section(&doc, "window"),
            debounce: section(&doc, "debounce"),
            bold_is_bright: doc
                .get("bold_is_bright")
                .and_then(toml_edit::Item::as_bool)
                .unwrap_or_default(),
        }
    }

    /// Resolves the theme from the named file + inline keys.
    #[cfg(all(feature = "std", feature = "serde"))]
    #[must_use]
    pub fn resolve_theme(&self) -> jetfish_color::Theme {
        self.theme.resolve_with(&theme_dirs())
    }
}

/// A table section of the config, or its default when absent or malformed.
#[cfg(feature = "serde")]
fn section<T: serde::de::DeserializeOwned + Default>(doc: &toml_edit::DocumentMut, key: &str) -> T {
    doc.get(key)
        .and_then(|item| item.to_owned().into_table().ok())
        .map(toml_edit::DocumentMut::from)
        .and_then(|doc| toml_edit::de::from_document(doc).ok())
        .unwrap_or_default()
}

#[cfg(all(test, feature = "serde", feature = "std"))]
mod tests {
    use super::*;

    #[test]
    fn inline_theme_resolves() {
        let cfg: Config = toml_edit::de::from_str(r##"
            [theme]
            foreground = "#ffffff"
            background = "#000000"
            palette = ["#000000", "#ff0000", "#00ff00", "#0000ff", "#ffff00", "#ff00ff", "#00ffff", "#ffffff", "#808080", "#ff8080", "#80ff80", "#8080ff", "#ffff80", "#ff80ff", "#80ffff", "#cccccc"]
        "##)
            .unwrap();
        let resolved = cfg.theme.resolve();
        assert_eq!(resolved.defaults.fg, 0xffffffff);
        assert_eq!(resolved.defaults.bg, 0x000000ff);
        assert_eq!(resolved.palette.entries()[1], 0xff0000ff);
    }

    #[test]
    fn config_unknown_keys_are_ignored() {
        let cfg: Config = toml_edit::de::from_str("bogus = 1").unwrap();
        assert_eq!(cfg.font.size, Font::DEFAULT.size);
    }

    #[test]
    fn from_toml_tolerates_invalid_keys_and_applies_valid_ones() {
        let cfg = Config::from_toml(
            r##"
            bogus = "ignored"
            bold_is_bright = true

            [font]
            family = "JetBrains Mono"
            size = 18
            bogus_font_key = true

            [window]
            opacity = "oops"

            [debounce]
            interactive_gap_ms = 99

            [theme]
            foreground = "#abcdef"
            "##,
        );
        assert!(cfg.bold_is_bright);
        assert_eq!(cfg.font.family.as_deref(), Some("JetBrains Mono"));
        assert_eq!(cfg.font.size, 18.0);
        assert_eq!(cfg.window.opacity, 1.0, "invalid window section falls back");
        assert_eq!(cfg.debounce.interactive_gap_ms, 99);
        assert_eq!(cfg.resolve_theme().defaults.fg, 0xabcdefff);
    }

    #[test]
    fn negative_padding_is_clamped_to_zero() {
        let cfg: Config = toml_edit::de::from_str(
            "[window.padding]\ntop = -10\nleft = -5\nright = 3\nbottom = 0\n",
        )
        .unwrap();
        let p = cfg.window.padding.clamped();
        assert_eq!((p.top, p.left, p.right, p.bottom), (0.0, 0.0, 3.0, 0.0));
    }

    #[test]
    fn empty_config_uses_defaults() {
        let cfg: Config = toml_edit::de::from_str("").unwrap();
        assert_eq!(cfg.font.size, Font::DEFAULT.size);
        assert!(cfg.font.ligatures, "ligatures default ON");
        assert_eq!(cfg.window.opacity, 1.0);
        assert_eq!(cfg.debounce.interactive_gap_ms, jetfish_protocol::INTERACTIVE_GAP_MS);
        assert_eq!(cfg.debounce.stream_relayout_ms, jetfish_protocol::STREAM_RELAYOUT_MS);
    }

    #[test]
    fn bad_emoji_presentation_falls_back() {
        let cfg = Config::from_toml(
            "[font]\nfamily = \"X\"\nsize = 18\nemoji_presentation = \"bogus\"\n",
        );
        assert_eq!(cfg.font.family.as_deref(), Some("X"));
        assert_eq!(cfg.font.size, 18.0);
        assert_eq!(cfg.font.line_height, 1.2);
        assert_eq!(cfg.font.emoji_presentation, jetfish_geometry::EmojiPresentationStyle::Emoji);
    }
}
