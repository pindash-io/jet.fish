// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Converts iTerm2-Color-Schemes `.itermcolors` themes to Jetfish `.toml`.
//!
//! Reads every `*.itermcolors` in `<dir>` and writes a `.toml` per theme.
//!
//! Usage: `iterm2-themes <dir> <toml-dir>`

use std::path::{Path, PathBuf};
use std::{env, fs};

use compact_str::CompactString;
use jetfish_config::ThemeConfig;
use plist::{Dictionary, Value};

type Error = Box<dyn std::error::Error>;

fn main() -> Result<(), Error> {
    let mut args = env::args().skip(1);
    let (Some(dir), Some(toml_dir)) = (args.next(), args.next()) else {
        eprintln!("usage: iterm2-themes <dir> <toml-dir>");
        std::process::exit(2);
    };
    fs::create_dir_all(&toml_dir)?;

    let mut count = 0;
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("itermcolors") {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let theme = convert(&path, &name)?;
        let toml = toml_edit::ser::to_string(&theme)?;
        fs::write(PathBuf::from(&toml_dir).join(format!("{name}.toml")), toml)?;
        count += 1;
    }
    println!("converted {count} themes");
    Ok(())
}

/// Reads one `.itermcolors` plist into a [`ThemeConfig`].
fn convert(path: &Path, name: &str) -> Result<ThemeConfig<CompactString>, Error> {
    let value = Value::from_file(path)?;
    let dict = value.as_dictionary().ok_or("theme is not a plist dictionary")?;
    Ok(theme(dict, name))
}

/// Maps an `.itermcolors` dictionary to a [`ThemeConfig`].
fn theme(dict: &Dictionary, name: &str) -> ThemeConfig<CompactString> {
    let color = |key: &str| dict.get(key).and_then(Value::as_dictionary).and_then(rgb_hex);
    let foreground = color("Foreground Color");
    let background = color("Background Color");
    let mut palette = Vec::with_capacity(16);
    for i in 0..16 {
        palette.push(color(&format!("Ansi {i} Color")).unwrap_or_default());
    }
    ThemeConfig {
        name: Some(CompactString::from(name)),
        foreground: foreground.clone(),
        background: background.clone(),
        // Fallbacks match iTerm2-Color-Schemes `apply_fallback_colors`.
        cursor: color("Cursor Color").or_else(|| foreground.clone()),
        cursor_text: color("Cursor Text Color").or_else(|| background.clone()),
        selection: color("Selection Color").or_else(|| foreground.clone()),
        selection_text: color("Selected Text Color").or_else(|| background.clone()),
        palette,
        bold_is_bright: None,
    }
}

/// A color dictionary's RGB components as `#rrggbb`.
fn rgb_hex(dict: &Dictionary) -> Option<CompactString> {
    let r = dict.get("Red Component").and_then(Value::as_real)?;
    let g = dict.get("Green Component").and_then(Value::as_real)?;
    let b = dict.get("Blue Component").and_then(Value::as_real)?;
    Some(hex((r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8))
}

/// `(r, g, b)` bytes as `#rrggbb`.
fn hex(r: u8, g: u8, b: u8) -> CompactString {
    let bytes = *vtty::const_hex::const_encode::<3, false>(&[r, g, b]).as_byte_array::<6>();
    let mut out = CompactString::with_capacity(7);
    out.push('#');
    out.push_str(core::str::from_utf8(&bytes).unwrap());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 0..255 channel as a 0..1 plist real.
    fn c(v: u8) -> f64 {
        f64::from(v) / 255.0
    }

    fn color(r: u8, g: u8, b: u8) -> Value {
        let mut d = Dictionary::new();
        d.insert("Red Component".to_owned(), Value::Real(c(r)));
        d.insert("Green Component".to_owned(), Value::Real(c(g)));
        d.insert("Blue Component".to_owned(), Value::Real(c(b)));
        Value::Dictionary(d)
    }

    #[test]
    fn maps_the_itermcolors_fields() {
        let mut dict = Dictionary::new();
        dict.insert("Ansi 0 Color".to_owned(), color(0x10, 0x0f, 0x0f));
        dict.insert("Foreground Color".to_owned(), color(0x10, 0x0f, 0x0f));
        dict.insert("Background Color".to_owned(), color(0xff, 0xfc, 0xf0));
        dict.insert("Cursor Color".to_owned(), color(0x10, 0x0f, 0x0f));
        dict.insert("Cursor Text Color".to_owned(), color(0xff, 0xfc, 0xf0));
        dict.insert("Selection Color".to_owned(), color(0xce, 0xcd, 0xc3));
        dict.insert("Selected Text Color".to_owned(), color(0x10, 0x0f, 0x0f));

        let theme = theme(&dict, "Flexoki Light");
        assert_eq!(theme.name.as_deref(), Some("Flexoki Light"));
        assert_eq!(theme.foreground.as_deref(), Some("#100f0f"));
        assert_eq!(theme.background.as_deref(), Some("#fffcf0"));
        assert_eq!(theme.cursor.as_deref(), Some("#100f0f"));
        assert_eq!(theme.cursor_text.as_deref(), Some("#fffcf0"));
        assert_eq!(theme.selection.as_deref(), Some("#cecdc3"));
        assert_eq!(theme.selection_text.as_deref(), Some("#100f0f"));
        assert_eq!(theme.palette.first().map(CompactString::as_str), Some("#100f0f"));
        assert!(theme.palette[1..].iter().all(CompactString::is_empty));
    }

    #[test]
    fn falls_back_missing_colors() {
        let mut dict = Dictionary::new();
        dict.insert("Foreground Color".to_owned(), color(0xff, 0x00, 0x00));
        dict.insert("Background Color".to_owned(), color(0x00, 0x00, 0xff));

        let theme = theme(&dict, "Fallback");
        assert_eq!(theme.cursor.as_deref(), Some("#ff0000"), "cursor ← foreground");
        assert_eq!(theme.cursor_text.as_deref(), Some("#0000ff"), "cursor text ← background");
        assert_eq!(theme.selection.as_deref(), Some("#ff0000"), "selection ← foreground");
        assert_eq!(theme.selection_text.as_deref(), Some("#0000ff"), "selected text ← background");
    }
}
