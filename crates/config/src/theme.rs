// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Color theme.
//!
//! [`ThemeConfig`] section and its resolved [`Theme`].

use alloc::vec::Vec;
#[cfg(all(feature = "std", feature = "serde"))]
use std::path::PathBuf;

use compact_str::CompactString;
#[cfg(feature = "std")]
use jetfish_color::Theme;
#[cfg(feature = "std")]
use vtty::hex_to_rgba_u32 as parse_hex;

/// A named theme file and/or inline colors.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct ThemeConfig<T = CompactString> {
    /// The bundled theme name.
    pub name: Option<CompactString>,
    /// The default foreground.
    pub foreground: Option<T>,
    /// The default background.
    pub background: Option<T>,
    /// The cursor color.
    pub cursor: Option<T>,
    /// The cursor text color.
    pub cursor_text: Option<T>,
    /// The selection background.
    pub selection: Option<T>,
    /// The selection foreground text.
    pub selection_text: Option<T>,
    /// The 16 palette colors, indexed `0..15`.
    pub palette: Vec<T>,
    /// `SGR 1`, bold, maps the 8 normal ANSI fg colors to their bright half.
    #[cfg_attr(feature = "serde", serde(default))]
    pub bold_is_bright: Option<bool>,
}

impl<T> Default for ThemeConfig<T> {
    fn default() -> Self {
        Self {
            name: None,
            foreground: None,
            background: None,
            cursor: None,
            cursor_text: None,
            selection: None,
            selection_text: None,
            palette: Vec::new(),
            bold_is_bright: None,
        }
    }
}

impl ThemeConfig<CompactString> {
    /// Resolves the inline keys to a [`Theme`], ignoring the named file.
    #[cfg(feature = "std")]
    #[must_use]
    pub fn resolve(&self) -> Theme {
        let mut resolved = ThemeConfig::<u32>::default();
        self.merge_into(&mut resolved);
        Self::themed(&resolved)
    }

    /// Resolves the theme, loading the named file first, then overlaying the
    /// inline keys.
    #[cfg(all(feature = "std", feature = "serde"))]
    #[must_use]
    pub fn resolve_with(&self, themes_dirs: &[PathBuf]) -> Theme {
        let mut resolved = ThemeConfig::<u32>::default();
        if let Some(name) = &self.name {
            let file = format!("{name}.toml");
            for dir in themes_dirs {
                let path = dir.join(&file);
                if let Ok(text) = std::fs::read_to_string(&path)
                    && let Ok(named) = toml_edit::de::from_str::<Self>(&text)
                {
                    named.merge_into(&mut resolved);
                    break;
                }
            }
        }
        self.merge_into(&mut resolved);
        Self::themed(&resolved)
    }

    /// Builds the [`Theme`] from a resolved `u32` config.
    #[cfg(feature = "std")]
    fn themed(resolved: &ThemeConfig<u32>) -> Theme {
        let mut ansi = jetfish_color::base16_palette();
        for (slot, &v) in ansi.iter_mut().zip(&resolved.palette) {
            *slot = v;
        }
        Theme::themed(
            &ansi,
            resolved.foreground,
            resolved.background,
            resolved.cursor,
            resolved.selection,
            resolved.selection_text,
        )
    }

    /// Overlays the set keys over `resolved`.
    #[cfg(feature = "std")]
    fn merge_into(&self, resolved: &mut ThemeConfig<u32>) {
        // A palette entry keeps its index. An inline color replaces the theme
        // file's slot, and any beyond that append.
        for (i, v) in self
            .palette
            .iter()
            .take(16)
            .enumerate()
            .filter_map(|(i, s)| parse_hex(s.as_str()).map(|v| (i, v)))
        {
            match resolved.palette.get_mut(i) {
                Some(slot) => *slot = v,
                None => resolved.palette.push(v),
            }
        }
        // One parse per set key, in the order the fields are documented.
        let set = |dst: &mut Option<u32>, src: Option<&CompactString>| {
            let Some(v) = src.map(CompactString::as_str).and_then(parse_hex) else {
                return;
            };
            *dst = Some(v);
        };
        set(&mut resolved.foreground, self.foreground.as_ref());
        set(&mut resolved.background, self.background.as_ref());
        set(&mut resolved.cursor, self.cursor.as_ref());
        set(&mut resolved.selection, self.selection.as_ref());
        set(&mut resolved.selection_text, self.selection_text.as_ref());
    }
}

#[cfg(all(test, feature = "serde", feature = "std"))]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_handles_hash_and_bare() {
        assert_eq!(parse_hex("#ff0000"), Some(0xff0000ff));
        assert_eq!(parse_hex("ff0000"), Some(0xff0000ff));
        assert_eq!(parse_hex("fff"), Some(0xffffffff));
        assert_eq!(parse_hex("#f00"), Some(0xff0000ff));
        assert_eq!(parse_hex("#0af"), Some(0x00aaffff));
        assert_eq!(parse_hex("ff"), None);
    }

    #[test]
    fn user_theme_dir_overrides_bundled() {
        let dir = std::env::temp_dir().join("jetfish-test-themes");
        std::fs::create_dir_all(&dir).unwrap();
        let custom = dir.join("My-Theme.toml");
        std::fs::write(
            &custom,
            r##"name = "My Theme"
    palette = [
        "#111111", "#222222", "#333333", "#444444",
        "#555555", "#666666", "#777777", "#888888",
        "#999999", "#aaaaaa", "#bbbbbb", "#cccccc",
        "#dddddd", "#eeeeee", "#ffffff", "#000000",
    ]
    "##,
        )
        .unwrap();

        let cfg: crate::Config = toml_edit::de::from_str(
            r##"[theme]
    name = "My-Theme"
    foreground = "#abcdef"
    "##,
        )
        .unwrap();
        let resolved = cfg.theme.resolve_with(std::slice::from_ref(&dir));
        assert_eq!(resolved.palette.entries()[0], 0x111111ff);
        assert_eq!(resolved.palette.entries()[1], 0x222222ff);
        // Inline foreground wins over the named theme.
        assert_eq!(resolved.defaults.fg, 0xabcdefff);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
