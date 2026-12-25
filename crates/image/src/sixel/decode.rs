// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Sixel payload decoding to an `RGBA` pixel buffer.

use alloc::vec;

use color::{Hsl, OpaqueColor, Srgb};
use vtty_simd::fearless_simd::prelude::*;
use vtty_simd::fearless_simd::{Simd, u8x16};

use super::image::SixelImage;

/// The maximum image dimensions, to bound the decode allocation.
const MAX_DIMENSION: u32 = 4096;

/// Decodes a sixel payload.
///
/// `None` for an empty/invalid stream.
///
/// `simd` is the dispatch token the caller obtained via
/// [`dispatch!`](vtty_simd::dispatch). The per-run fill never re-detects
/// the level.
#[must_use]
pub fn decode_sixel<S: Simd>(simd: S, data: &[u8]) -> Option<SixelImage> {
    let (attrs, consumed) = parse_raster_attrs(data);
    let data = &data[consumed..];

    // Declared dims clip; otherwise the buffer grows as we decode.
    let (declared_w, declared_h) = match attrs {
        Some(a) => (
            (a.width > 0).then_some(a.width.min(MAX_DIMENSION)),
            (a.height > 0).then_some(a.height.min(MAX_DIMENSION)),
        ),
        None => (None, None),
    };

    let mut palette = [[0_u8; 3]; 256];
    let mut width = declared_w.unwrap_or(0);
    let mut height = declared_h.unwrap_or(0);
    let mut pixels = vec![0_u8; (width * height * 4) as usize];

    // `color` is `RGBA`. An undefined `#0` draws transparent pixels, the
    // terminal background shows through, as yazi's encoder expects. Cache
    // that per `#`.
    let mut color = [255_u8; 4]; // default: white, opaque
    let mut bg_is_color = false;
    let mut col = 0_u32;
    let mut row = 0_u32;
    let mut max_col = 0_u32;
    let mut max_row = 0_u32;
    let mut i = 0;

    while i < data.len() {
        match data[i] {
            b'#' => {
                i += 1;
                let Some((n, c)) = parse_num(&data[i..]) else {
                    break;
                };
                i += c;
                let idx = n.min(255) as usize;
                if data.get(i) == Some(&b';') {
                    // #n;colorspace;c1;c2;c3 means colorspace 1=hls, 2=`RGB`.
                    let Some((rgb, c)) = parse_color(&data[i..]) else {
                        break;
                    };
                    i += c;
                    palette[idx] = rgb;
                    if idx == 0 {
                        bg_is_color = true;
                    }
                }
                let rgb = palette[idx];
                // An undefined `#0` is transparent, alpha 0. Otherwise opaque.
                let alpha = if idx == 0 && !bg_is_color { 0 } else { 255 };
                color = [rgb[0], rgb[1], rgb[2], alpha];
            }
            b'$' => {
                col = 0;
                i += 1;
            }
            b'-' => {
                row += 1;
                col = 0;
                max_row = max_row.max(row);
                i += 1;
            }
            b'!' => {
                i += 1;
                let Some((n, c)) = parse_num(&data[i..]) else {
                    break;
                };
                i += c;
                if let Some(&s @ 0x3f..=0x7e) = data.get(i) {
                    put_grow(
                        simd,
                        &mut pixels,
                        &mut width,
                        &mut height,
                        declared_w,
                        declared_h,
                        col,
                        row,
                        n,
                        s,
                        color,
                    );
                    col += n;
                    max_col = max_col.max(col);
                    i += 1;
                }
            }
            s @ 0x3f..=0x7e => {
                put_grow(
                    simd,
                    &mut pixels,
                    &mut width,
                    &mut height,
                    declared_w,
                    declared_h,
                    col,
                    row,
                    1,
                    s,
                    color,
                );
                col += 1;
                max_col = max_col.max(col);
                i += 1;
            }
            _ => i += 1, // `"` raster attrs and separators are ignored
        }
    }

    // A declared dimension wins; otherwise the drawn bounds supply it. The
    // buffer grew to the drawn bounds during decode; `resize` pads the
    // trailing transparent rows a final `-` left undrawn.
    if (declared_w.is_none() || declared_h.is_none()) && max_col == 0 {
        // An attribute-less payload with no drawn pixels is empty/invalid.
        return None;
    }
    let width = declared_w.unwrap_or(max_col).min(MAX_DIMENSION);
    let height = declared_h.unwrap_or((max_row + 1) * 6).min(MAX_DIMENSION);
    let (aspect_x, aspect_y) = attrs
        .filter(|a| a.aspect_x > 0 && a.aspect_y > 0)
        .map_or((2, 1), |a| (a.aspect_x, a.aspect_y));
    pixels.resize((width * height * 4) as usize, 0);

    Some(SixelImage { width, height, aspect_x, aspect_y, pixels })
}

/// Grows the pixel buffer to fit a run at `(col, row)`, then draws it. When a
/// dimension is declared, the buffer is fixed and [`put_sixel_run`] clips.
#[inline(always)]
#[allow(clippy::too_many_arguments, reason = "decode loop local")]
fn put_grow<S: Simd>(
    simd: S,
    pixels: &mut Vec<u8>,
    width: &mut u32,
    height: &mut u32,
    declared_w: Option<u32>,
    declared_h: Option<u32>,
    col: u32,
    row: u32,
    n: u32,
    sixel: u8,
    color: [u8; 4],
) {
    if declared_w.is_none() {
        let need = (col + n).min(MAX_DIMENSION);
        if need > *width {
            // Double so the width grows amortized, not once per column.
            let new_w = need.max((*width * 2).max(1)).min(MAX_DIMENSION);
            grow_width(pixels, *width, new_w, *height);
            *width = new_w;
        }
    }
    if declared_h.is_none() {
        let need = ((row + 1) * 6).min(MAX_DIMENSION);
        if need > *height {
            grow_height(pixels, *width, need);
            *height = need;
        }
    }
    put_sixel_run(simd, pixels, *width, *height, col, row, n, sixel, color);
}

/// Re-lays out the row-major buffer from `old_w` to `new_w` columns, inserting
/// transparent padding at the end of each pixel row.
fn grow_width(pixels: &mut Vec<u8>, old_w: u32, new_w: u32, height: u32) {
    let mut grown = vec![0_u8; (new_w * height * 4) as usize];
    let row_bytes = (old_w * 4) as usize;
    let new_stride = (new_w * 4) as usize;
    for r in 0..height as usize {
        let src = r * row_bytes;
        let dst = r * new_stride;
        grown[dst..dst + row_bytes].copy_from_slice(&pixels[src..src + row_bytes]);
    }
    *pixels = grown;
}

/// Appends transparent pixel rows to the buffer.
fn grow_height(pixels: &mut Vec<u8>, width: u32, new_height: u32) {
    pixels.resize((width * new_height * 4) as usize, 0);
}

/// The `"Pan;Pad;Ph;Pv` raster attributes.
#[derive(Clone, Copy)]
struct RasterAttrs {
    /// The pixel aspect numerator, `Pan`.
    aspect_x: u16,
    /// The pixel aspect denominator, `Pad`.
    aspect_y: u16,
    /// The width in pixels, `Ph`. 0 = unset.
    width: u32,
    /// The height in pixels, `Pv`. 0 = unset.
    height: u32,
}

/// Parses a leading `"Pan;Pad;Ph;Pv` raster attribute. Returns the attributes
/// and the consumed count, `(None, 0)` when absent or malformed.
fn parse_raster_attrs(data: &[u8]) -> (Option<RasterAttrs>, usize) {
    let [b'"', rest @ ..] = data else {
        return (None, 0);
    };
    let Some((pan, c)) = parse_num(rest) else {
        return (None, 0);
    };
    let mut pos = 1 + c;
    let mut attrs = [0_u32; 3];
    for slot in &mut attrs {
        let Some((v, c)) = parse_semicolon_num(&data[pos..]) else {
            break;
        };
        *slot = v;
        pos += c;
    }
    if pan == 0 || attrs[0] == 0 {
        return (None, 0);
    }
    let attrs = RasterAttrs {
        aspect_x: pan.min(65535) as u16,
        aspect_y: attrs[0].min(65535) as u16,
        width: attrs[1],
        height: attrs[2],
    };
    (Some(attrs), pos)
}

/// Writes one sixel, 6 vertical pixels, across `n` columns, clamped to
/// the buffer bounds. Each row is a contiguous simd broadcast.
#[inline]
fn put_sixel_run<S: Simd>(
    simd: S,
    pixels: &mut [u8],
    width: u32,
    height: u32,
    col: u32,
    row: u32,
    n: u32,
    sixel: u8,
    color: [u8; 4],
) {
    if col >= width || row * 6 >= height {
        return;
    }
    // Hoist the row/col base + stride out of the bit loop, the 6-iteration loop
    // stays a simple independent-branch scan that the compiler unrolls.
    let bits = sixel - 0x3f;
    let base = (row * 6 * width + col) as usize * 4;
    let stride = width as usize * 4;
    let n = n.min(width - col);
    if n == 0 {
        return;
    }
    let len = n as usize * 4;
    for bit in 0..6 {
        if bits & (1 << bit) != 0 {
            let off = base + bit * stride;
            fill_rgba(simd, &mut pixels[off..off + len], color);
        }
    }
}

/// Broadcast-fills a contiguous `RGBA` span via `vtty_simd`.
#[inline]
fn fill_rgba<S: Simd>(simd: S, dst: &mut [u8], color: [u8; 4]) {
    let (chunks, remainder) = dst.as_chunks_mut::<16>();

    if !chunks.is_empty() {
        let pattern = u8x16::load_array(
            simd,
            [
                color[0], color[1], color[2], color[3], color[0], color[1], color[2], color[3],
                color[0], color[1], color[2], color[3], color[0], color[1], color[2], color[3],
            ],
        );
        for d in chunks {
            pattern.store_slice(d);
        }
    }

    // The sub-16-byte tail, under 4 pixels, falls back to scalar 4-byte copies;
    // a full `u8x16` store needs exactly four pixels, handled by `chunks` above.
    for d in remainder.as_chunks_mut::<4>().0 {
        d.copy_from_slice(&color);
    }
}

/// Parses a DECIMAL number at the front, returning `(value, consumed)`.
const fn parse_num(data: &[u8]) -> Option<(u32, usize)> {
    let mut pos = 0;
    let mut v = 0_u32;
    while pos < data.len() && data[pos].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add((data[pos].saturating_sub(b'0')) as u32);
        pos += 1;
    }
    if pos == 0 {
        return None;
    }
    Some((v, pos))
}

/// Parses `;<number>` at the front, returning `(value, consumed)`.
const fn parse_semicolon_num(data: &[u8]) -> Option<(u32, usize)> {
    let [b';', rest @ ..] = data else {
        return None;
    };
    match parse_num(rest) {
        Some((v, c)) => Some((v, c + 1)),
        None => None,
    }
}

/// Parses `;colorspace;c1;c2;c3` into `[r, g, b]` and the consumed count.
///
/// - `1` = `HLS`, hue, lightness, saturation.
/// - `2` = `RGB`.
fn parse_color(data: &[u8]) -> Option<([u8; 3], usize)> {
    // `;colorspace;c1;c2;c3`.
    let mut vals = [0_u32; 4];
    let mut pos = 0;
    for slot in &mut vals {
        let (v, c) = parse_semicolon_num(&data[pos..])?;
        *slot = v;
        pos += c;
    }
    let [colorspace, c1, c2, c3] = vals;
    let rgb = match colorspace {
        // 1 = `HLS`, hue 0-360, lightness 0-100, saturation 0-100.
        1 => hsl_to_rgb(c1, c2, c3),
        // 2 = `RGB` or unknown, red, green, blue, each 0-100%.
        _ => [scale(c1), scale(c2), scale(c3)],
    };
    Some((rgb, pos))
}

/// Converts sixel `HLS`, hue 0-360, lightness 0-100, saturation 0-100, to `RGB`.
fn hsl_to_rgb(hue: u32, light: u32, sat: u32) -> [u8; 3] {
    // `color`'s `Hsl` is `(hue, saturation, lightness)`; sixel `HLS` is
    // `(hue, lightness, saturation)`.
    let [r, g, b, _] = OpaqueColor::<Hsl>::new([hue as f32, sat as f32, light as f32])
        .convert::<Srgb>()
        .to_rgba8()
        .to_u8_array();
    [r, g, b]
}

/// Scales a sixel color component. `..=100` is a percentage, `101..=255` is
/// the raw value, and above is clamped to 255.
const fn scale(v: u32) -> u8 {
    match v {
        ..=100 => (v * 255 / 100) as u8,
        101..=255 => v as u8,
        _ => 255,
    }
}
