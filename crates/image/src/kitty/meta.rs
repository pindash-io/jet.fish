// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Kitty graphics control header parsing, `key=value` pairs.

use alloc::vec::Vec;

use compact_str::CompactString;
use glam::UVec2;

#[cfg(feature = "std")]
use super::decode::decode_kitty_file;
use super::decode::decode_kitty_rgba;

/// A parsed kitty graphics control header, `DCS q` / `APC _G`.
///
/// `key=value` pairs before the `;` that separates the payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KittyMeta {
    /// The image id, the `i=` key.
    pub id: u32,
    /// The transmission action, the `a=` key, one of `t`, `T`, `p`, `P`, `q`, `f`.
    pub action: char,
    /// The pixel size, the `s=`/`v=` keys.
    pub size: UVec2,
    /// The cell size, the `c=`/`r=` keys, the cell-dimension form of `s=`/`v=`.
    pub cell_size: UVec2,
    /// The source-rect origin, the `x=`/`y=` keys, crops the image before display.
    pub src: UVec2,
    /// The source-rect size, the `w=`/`h=` keys, 0 means the full image.
    pub src_size: UVec2,
    /// The pixel format, the `f=` key.
    ///
    /// 24 = `RGB`, 32 = `RGBA`, 100 = `PNG`.
    pub format: u8,
    /// The transmission medium, the `t=` key.
    ///
    /// `d` = direct base64 in the payload, `f`/`t`/`s` = file / temp
    /// file / shared memory.
    pub medium: char,
    /// The compression, the `o=` key. `z` = zlib-compressed payload, rfc 1950.
    pub compression: char,
    /// Whether more chunks follow, the `m=1` key.
    ///
    /// Payload is appended to the previous chunk's base64 instead
    /// of decoded as a complete image.
    pub more: bool,
    /// The quiet flag, the `q=` key.
    ///
    /// 1 suppresses ok responses, 2 suppresses all responses. It does
    /// not gate display, that is the `t` versus `T` action.
    pub quiet: u8,
    /// The placement id, the `p=` key, unique per placement for
    /// acknowledgements and move/replace.
    pub placement_id: u32,
    /// The cursor movement policy, the `C=` key.
    ///
    /// `false`, `C=1`, leaves the cursor. `true`, the default `C=0`, moves
    /// right `c` / down `r-1` after placement.
    pub cursor_move: bool,
    /// The pixel offset within the starting cell, the uppercase `X=`/`Y=` keys.
    pub cell_offset: UVec2,
    /// The z-index, the `z=` key. Negative draws the image under the text.
    pub z_index: i32,
    /// The delete specifier, the `d=` key, for `a=d`.
    ///
    /// `a`/`A` = all visible, `i`/`I` = the image id.
    pub delete_spec: char,
    /// The unicode placeholder, the `U=1` key.
    ///
    /// Image is placed through the U+10EEEE placeholder cells instead
    /// of the cursor anchor.
    pub unicode_placeholder: bool,
}

impl KittyMeta {
    /// Parses a kitty graphics control header, the `key=value` pairs before
    /// the `;` payload separator.
    #[must_use]
    pub fn new(bytes: &[u8]) -> Self {
        let mut meta = Self::default();
        for (k, v) in bytes.split(|&b| b == b',').flat_map(|pair| pair.split_once(|&b| b == b'=')) {
            match k {
                b"a" => meta.action = first_char(v).unwrap_or(meta.action),
                b"i" => meta.id = parse_num(v).unwrap_or_default(),
                b"s" => meta.size.x = parse_num(v).unwrap_or_default(),
                b"v" => meta.size.y = parse_num(v).unwrap_or_default(),
                // `c`/`r` are the cell form of `s`/`v` pixels. Clients such as jcode send
                // cells, so both must parse or their size stays 0.
                b"c" => meta.cell_size.x = parse_num(v).unwrap_or_default(),
                b"r" => meta.cell_size.y = parse_num(v).unwrap_or_default(),
                // Source rect, which part of the image to display, used when the image
                // is cropped to fit the space below the cursor.
                b"x" => meta.src.x = parse_num(v).unwrap_or_default(),
                b"y" => meta.src.y = parse_num(v).unwrap_or_default(),
                b"w" => meta.src_size.x = parse_num(v).unwrap_or_default(),
                b"h" => meta.src_size.y = parse_num(v).unwrap_or_default(),
                b"f" => meta.format = parse_num(v).unwrap_or(meta.format),
                // Transmission medium, the `t=` key, d=direct, f/t/s=file/temp/shm.
                b"t" => meta.medium = first_char(v).unwrap_or(meta.medium),
                // Compression, the `o=` key. z = zlib, rfc 1950.
                b"o" => meta.compression = first_char(v).unwrap_or(meta.compression),
                // Chunking. `m=1` = more chunks follow, append without decoding,
                // `m=0`/absent = final chunk, decode the accumulated base64.
                b"m" => meta.more = parse_num::<u8>(v).is_some_and(|n| n != 0),
                // Quiet/placement, the `q=` key. 1 = suppress ok responses,
                // 2 = suppress all responses. Display is gated by `t` versus `T`.
                b"q" => meta.quiet = parse_num(v).unwrap_or(meta.quiet),
                // Placement id, the `p=` key, for acknowledgements and move/replace.
                b"p" => {
                    meta.placement_id = parse_num(v).unwrap_or(meta.placement_id);
                }
                // Cursor movement policy, the `C=` key. `C=1` leaves the cursor.
                b"C" if let Some(n) = parse_num::<u8>(v) => {
                    meta.cursor_move = n != 1;
                }
                // Pixel offset within the starting cell, the uppercase `X=`/`Y=` keys.
                b"X" => {
                    meta.cell_offset.x = parse_num(v).unwrap_or(meta.cell_offset.x);
                }
                b"Y" => {
                    meta.cell_offset.y = parse_num(v).unwrap_or(meta.cell_offset.y);
                }
                // z-index, the `z=` key. Negative draws under the text.
                b"z" => meta.z_index = parse_num(v).unwrap_or(meta.z_index),
                // Delete specifier, the `d=` key, for `a=d`.
                b"d" => meta.delete_spec = first_char(v).unwrap_or(meta.delete_spec),
                // Unicode placeholder, the `U=1` key, places through the U+10EEEE
                // placeholder cells instead of the cursor anchor.
                b"U" => {
                    meta.unicode_placeholder = parse_num::<u8>(v).is_some_and(|n| n != 0);
                }
                _ => {}
            }
        }
        meta
    }

    /// Decodes the payload by transmission medium.
    ///
    /// `d` = direct base64 with optional `o=z` zlib, `f`/`t` =
    /// a base64-encoded file path.
    #[must_use]
    pub fn decode(&self, base64: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
        match self.medium {
            'd' => decode_kitty_rgba(
                base64,
                self.format,
                self.size.x,
                self.size.y,
                self.compression == 'z',
            ),
            #[cfg(feature = "std")]
            'f' | 't' => decode_kitty_file(base64, self.format, self.size.x, self.size.y),
            _ => None,
        }
    }
}

impl Default for KittyMeta {
    #[inline]
    fn default() -> Self {
        Self {
            id: 0,
            action: 't',
            size: UVec2::ZERO,
            cell_size: UVec2::ZERO,
            src: UVec2::ZERO,
            src_size: UVec2::ZERO,
            format: 24,
            medium: 'd',
            compression: ' ',
            more: false,
            quiet: 0,
            placement_id: 0,
            cursor_move: true,
            cell_offset: UVec2::ZERO,
            z_index: 0,
            delete_spec: 'a',
            unicode_placeholder: false,
        }
    }
}

/// A decoded kitty image, `DCS q` / `APC _G`.
///
/// Control header plus the base64-decoded payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KittyImage {
    /// The control header, `a=`, `f=`, `s=`, `v=`, `i=`, and more.
    pub meta: KittyMeta,
    /// The decoded payload bytes.
    ///
    /// Raw `RGB`/`RGBA`, `f=24`/32, or `PNG`, `f=100`.
    pub pixels: Vec<u8>,
}

/// Parses an ASCII DECIMAL integer from bytes.
fn parse_num<T: core::str::FromStr>(v: &[u8]) -> Option<T> {
    CompactString::from_utf8(v).ok()?.parse().ok()
}

/// Returns the first byte as a `char`.
#[inline]
fn first_char(v: &[u8]) -> Option<char> {
    v.first().copied().map(char::from)
}
