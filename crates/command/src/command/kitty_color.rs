// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC` 21, the Kitty Color Protocol.
//!
//! Queries, sets and resets colors by key (`foreground`, `background`,
//! `cursor`, `selection_*`, or an ANSI index).

use alloc::string::String;
use alloc::vec::Vec;

use bases::Base64;
use compact_str::{CompactString, format_compact};
use jetfish_color::{Defaults, Highlight, Palette};
use smallvec::SmallVec;
use vtty::{ColorId, rgb_spec};

/// The color key (`Pk` in `Pk = Pv`).
///
/// Default colors, the cursor, the selection, or an ANSI palette entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KittyColorKey {
    /// The empty `Pk=` value.
    ///
    /// The dynamic color: default fg/bg, reverse-video cursor, or an unset
    /// ANSI entry.
    None,
    /// The default foreground text color (`foreground`).
    Foreground,
    /// The default background color (`background`).
    Background,
    /// The color of the text cursor (`cursor`).
    Cursor,
    /// The color of text under the cursor (not tracked) (`cursor_text`).
    CursorText,
    /// The selection background color (`selection_background`).
    SelectionBackground,
    /// The selection foreground color (`selection_foreground`).
    SelectionForeground,
    /// `0..=255` ANSI palette entry.
    Palette(usize),
}

impl KittyColorKey {
    /// Returns the wire form of this key.
    ///
    /// The name, or the bare index for a palette entry.
    #[must_use]
    pub fn to_string(self) -> CompactString {
        match self {
            Self::None => "".into(),
            Self::Foreground => "foreground".into(),
            Self::Background => "background".into(),
            Self::Cursor => "cursor".into(),
            Self::CursorText => "cursor_text".into(),
            Self::SelectionBackground => "selection_background".into(),
            Self::SelectionForeground => "selection_foreground".into(),
            Self::Palette(index) => format_compact!("{index}"),
        }
    }

    /// Parses an `OSC` 21 key name.
    ///
    /// A bare `0..=255` index maps to the palette entry.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        Some(match bytes {
            b"foreground" => Self::Foreground,
            b"background" => Self::Background,
            b"cursor" => Self::Cursor,
            b"cursor_text" => Self::CursorText,
            b"selection_background" => Self::SelectionBackground,
            b"selection_foreground" => Self::SelectionForeground,
            digits => Self::Palette(ansi_index(digits)?),
        })
    }

    /// Resolves this key to its current value.
    ///
    /// `Some(rgb)` for a concrete color, `None` for the dynamic/unset color,
    /// which is replied as the empty `Pk=`.
    #[must_use]
    pub(crate) fn resolve_with(
        self,
        defaults: &Defaults<u32>,
        highlight: &Highlight<u32>,
        palette: &Palette,
    ) -> Option<u32> {
        let rgb = match self {
            Self::None => return None,
            // The effective default: the `OSC` 10/11 override, else the theme
            // default.
            Self::Foreground => palette.default_fg().unwrap_or(defaults.fg),
            Self::Background => palette.default_bg().unwrap_or(defaults.bg),
            Self::Cursor => defaults.cursor,
            // Not tracked: dynamic (takes the text color).
            Self::CursorText => return None,
            Self::SelectionBackground => highlight.bg?,
            Self::SelectionForeground => highlight.fg?,
            Self::Palette(index) => palette.get(ColorId::from(index))?,
        };
        Some(rgb)
    }
}

/// A single `Pk = Pv` pair of an `OSC` 21 payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KittyColorOp {
    /// Queries the current value (`Pk = ?`).
    Query(KittyColorKey),
    /// Sets the value.
    ///
    /// `rgb: None` is the empty `Pk=` value, which sets the dynamic color
    /// ([`KittyColorKey::None`]).
    Set {
        /// The color key.
        key: KittyColorKey,
        /// The `0xRRGGBBAA` color, or `None` for the dynamic/empty value.
        rgb: Option<u32>,
    },
    /// Resets to the default (`Pk` (no `=`)).
    Reset(KittyColorKey),
    /// Unrecognized key, replied as `unknown=<base64>` (kitty).
    Unknown(String),
}

impl KittyColorOp {
    /// Decodes one `Pk = Pv` pair.
    ///
    /// `None` skips an invalid color value.
    #[must_use]
    pub fn parse(pair: &[u8]) -> Option<Self> {
        // Split on the first `=`; a pair without one is a bare key (reset).
        let (key, value) = match pair.split_once(|&b| b == b'=') {
            Some((k, v)) => (k, Some(v)),
            None => (pair, None),
        };
        let Some(key) = KittyColorKey::parse(key) else {
            // An unrecognized key: keep it (queries reply `unknown=`).
            return Some(Self::Unknown(String::from_utf8_lossy(key).into()));
        };
        Some(match value {
            Some(b"?") => Self::Query(key),
            Some(b"") => Self::Set { key, rgb: None },
            Some(v) => Self::Set { key, rgb: Some(vtty::osc_to_rgba_u32(v)?) },
            None => Self::Reset(key),
        })
    }

    /// Decodes the `Pk = Pv ; ...` payload into ops.
    ///
    /// Unrecognized keys become [`KittyColorOp::Unknown`] (replied as
    /// `unknown=`); `None` when no op decodes.
    #[must_use]
    pub fn parse_all(pairs: &[&[u8]]) -> Option<Vec<Self>> {
        let ops: Vec<_> = pairs.iter().filter_map(|&pair| Self::parse(pair)).collect();
        (!ops.is_empty()).then_some(ops)
    }
}

/// A resolved query-reply field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReplyEntry {
    /// `Pk = value` (the empty value for the dynamic color).
    Color(KittyColorKey, Option<u32>),
    /// `unknown = <base64>` (the raw unrecognized key name).
    Unknown(String),
}

impl ReplyEntry {
    /// Appends this entry's `Pk = value` (or `unknown = <base64>`) wire form.
    fn append_to(&self, out: &mut CompactString) {
        match self {
            Self::Color(key, rgb) => {
                out.push_str(&key.to_string());
                out.push('=');
                if let Some(rgb) = rgb {
                    out.push_str(&rgb_spec(*rgb));
                }
            }
            Self::Unknown(name) => {
                out.push_str("unknown=");
                out.push_str(&Base64::encode(name.as_bytes()));
            }
        }
    }
}

/// Parses a bare `0..=255` ANSI index (all DECIMAL digits, capped at 255).
fn ansi_index(bytes: &[u8]) -> Option<usize> {
    let mut index = 0_usize;
    for &b in bytes {
        let d = b.checked_sub(b'0').filter(|&d| d <= 9)?;
        index = index * 10 + d as usize;
        if index > 255 {
            return None;
        }
    }
    Some(index)
}

/// Applies the full `OSC` 21 payload to the shared color state.
///
/// Mutates the set/reset ops, resolves the query ops, and returns the reply,
/// if any.
#[must_use]
pub fn apply(
    palette: &mut Palette,
    defaults: &mut Defaults<u32>,
    highlight: &mut Highlight<u32>,
    ops: &[KittyColorOp],
) -> Option<CompactString> {
    let mut entries = SmallVec::<ReplyEntry, 2>::new();
    for op in ops {
        match op {
            KittyColorOp::Query(key) => {
                entries
                    .push(ReplyEntry::Color(*key, key.resolve_with(defaults, highlight, palette)));
            }
            KittyColorOp::Unknown(name) => {
                entries.push(ReplyEntry::Unknown(name.clone()));
            }
            KittyColorOp::Set { key, rgb: None } => match key {
                // Dynamic: cursor takes the text color, selection reverses.
                KittyColorKey::Cursor => defaults.cursor = defaults.fg,
                KittyColorKey::SelectionBackground => highlight.bg = None,
                KittyColorKey::SelectionForeground => highlight.fg = None,
                // `foreground`/`background` have no dynamic value (kitty:
                // "not applicable"); `cursor_text` and ANSI entries are not
                // tracked / not allowed to be dynamic.
                _ => {}
            },
            KittyColorOp::Set { key, rgb: Some(rgb) } => match key {
                KittyColorKey::Foreground => {
                    palette.set_default_fg(Some(*rgb));
                }
                KittyColorKey::Background => {
                    palette.set_default_bg(Some(*rgb));
                }
                KittyColorKey::Cursor => defaults.cursor = *rgb,
                KittyColorKey::CursorText => {}
                KittyColorKey::SelectionBackground => {
                    highlight.bg = Some(*rgb);
                }
                KittyColorKey::SelectionForeground => {
                    highlight.fg = Some(*rgb);
                }
                KittyColorKey::Palette(index) => {
                    palette.set_entry(*index, *rgb);
                }
                KittyColorKey::None => {}
            },
            KittyColorOp::Reset(key) => match key {
                KittyColorKey::Foreground => palette.set_default_fg(None),
                KittyColorKey::Background => palette.set_default_bg(None),
                KittyColorKey::Cursor => defaults.cursor = defaults.fg,
                KittyColorKey::CursorText => {}
                KittyColorKey::SelectionBackground => highlight.bg = None,
                KittyColorKey::SelectionForeground => highlight.fg = None,
                KittyColorKey::Palette(index) => palette.reset_entry(*index),
                KittyColorKey::None => {}
            },
        }
    }
    reply(&entries)
}

/// Formats an `OSC` 21 reply for the resolved fields.
///
/// The wire form is `ESC]21;Pk=value;... ESC \`. A dynamic/unset color is the
/// empty `Pk=`; an unknown key is `unknown=<base64>`.
pub(crate) fn reply(entries: &[ReplyEntry]) -> Option<CompactString> {
    if entries.is_empty() {
        return None;
    }
    let mut out = CompactString::from("\x1b]21");
    for entry in entries {
        out.push(';');
        entry.append_to(&mut out);
    }
    out.push_str("\x1b\\");
    Some(out)
}

/// Encodes the ops back into the `OSC 21 ; Pk = Pv ; ... st` wire bytes.
pub(crate) fn encode(ops: &[KittyColorOp]) -> SmallVec<u8, 8> {
    let mut out = SmallVec::with_capacity(16);
    out.extend_from_slice_copy(b"\x1b]21");
    for op in ops {
        out.push(b';');
        match op {
            KittyColorOp::Unknown(name) => {
                out.extend_from_slice_copy(name.as_bytes());
                out.extend_from_slice_copy(b"=?");
            }
            KittyColorOp::Query(key) => {
                out.extend_from_slice_copy(key.to_string().as_bytes());
                out.extend_from_slice_copy(b"=?");
            }
            KittyColorOp::Set { key, rgb } => {
                out.extend_from_slice_copy(key.to_string().as_bytes());
                out.push(b'=');
                if let Some(rgb) = rgb {
                    out.extend_from_slice_copy(rgb_spec(*rgb).as_bytes());
                }
            }
            KittyColorOp::Reset(key) => {
                out.extend_from_slice_copy(key.to_string().as_bytes());
            }
        }
    }
    out.extend_from_slice_copy(b"\x1b\\");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_query_set_reset_dynamic() {
        let ops = KittyColorOp::parse_all(&[
            b"foreground=?".as_slice(),
            b"cursor=rgb:ff/00/00".as_slice(),
            b"background".as_slice(),
            b"cursor=".as_slice(),
            b"255=?".as_slice(),
            b"unknown=?".as_slice(),
        ])
        .expect("valid ops");
        assert_eq!(
            ops,
            vec![
                KittyColorOp::Query(KittyColorKey::Foreground),
                KittyColorOp::Set { key: KittyColorKey::Cursor, rgb: Some(0xff00_00ff) },
                KittyColorOp::Reset(KittyColorKey::Background),
                KittyColorOp::Set { key: KittyColorKey::Cursor, rgb: None },
                KittyColorOp::Query(KittyColorKey::Palette(255)),
                KittyColorOp::Unknown("unknown".into()),
            ]
        );
    }

    #[test]
    fn parse_unknown_key_is_an_op() {
        assert_eq!(
            KittyColorOp::parse_all(&[b"nonsense=?".as_slice()]),
            Some(vec![KittyColorOp::Unknown("nonsense".into())])
        );
    }

    #[test]
    fn encode_round_trip() {
        let ops = vec![
            KittyColorOp::Query(KittyColorKey::Foreground),
            KittyColorOp::Set { key: KittyColorKey::Cursor, rgb: Some(0xff00_00ff) },
            KittyColorOp::Reset(KittyColorKey::Background),
            KittyColorOp::Set { key: KittyColorKey::Cursor, rgb: None },
            KittyColorOp::Query(KittyColorKey::Palette(255)),
            KittyColorOp::Unknown("nonsense".into()),
        ];
        let encoded = encode(&ops);
        assert_eq!(
            &encoded[..],
            b"\x1b]21;foreground=?;cursor=rgb:ffff/0000/0000;background;cursor=;255=?;nonsense=?\x1b\\"
        );
        // The encoded bytes decode back to the same ops.
        let pairs = &[
            b"21".as_slice(),
            b"foreground=?".as_slice(),
            b"cursor=rgb:ffff/0000/0000".as_slice(),
            b"background".as_slice(),
            b"cursor=".as_slice(),
            b"255=?".as_slice(),
            b"nonsense=?".as_slice(),
        ];
        assert_eq!(KittyColorOp::parse_all(&pairs[1..]), Some(ops));
    }

    #[test]
    fn reply_formats_dynamic_and_unknown() {
        let entries = [
            ReplyEntry::Color(KittyColorKey::Foreground, Some(0xff_ff_ff_ff)),
            ReplyEntry::Color(KittyColorKey::CursorText, None),
            ReplyEntry::Unknown("nonsense".into()),
        ];
        assert_eq!(
            reply(&entries).unwrap(),
            "\x1b]21;foreground=rgb:ffff/ffff/ffff;cursor_text=;unknown=bm9uc2Vuc2U=\x1b\\"
        );
    }

    #[test]
    fn resolve_maps_keys() {
        let defaults = Defaults { fg: 0x00_11_22_ff, bg: 0x33_44_55_ff, cursor: 0x66_77_88_ff };
        let highlight = Highlight { fg: Some(0x99_aa_bb_ff), bg: None };
        let mut palette = Palette::new();
        palette.set_entry(7, 0x12_34_56_ff);
        assert_eq!(
            KittyColorKey::Foreground.resolve_with(&defaults, &highlight, &palette),
            Some(0x00_11_22_ff)
        );
        assert_eq!(
            KittyColorKey::SelectionBackground.resolve_with(&defaults, &highlight, &palette),
            None
        );
        assert_eq!(
            KittyColorKey::Palette(7).resolve_with(&defaults, &highlight, &palette),
            Some(0x12_34_56_ff)
        );
    }
}
