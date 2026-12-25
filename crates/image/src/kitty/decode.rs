// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Kitty payload decoding.
//!
//! Decodes Base64 to raw `RGB`/`RGBA` or `PNG`.

use alloc::vec::Vec;

use crate::MAX_IMAGE_PAYLOAD;

/// Decodes kitty image data to `RGBA` pixels.
///
/// Decodes Base64, then the raw bytes via [`decode_kitty_raw`].
#[must_use]
pub fn decode_kitty_rgba(
    data: &[u8],
    format: u8,
    width: u32,
    height: u32,
    compressed: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    use bases::Base64;
    let decoded = Base64::decode(data).ok()?;
    let decoded = if compressed {
        // Inflate a zlib stream, RFC 1950.
        miniz_oxide::inflate::decompress_to_vec_zlib(&decoded).ok()?
    } else {
        decoded
    };
    decode_kitty_raw(&decoded, format, width, height)
}

/// Decodes raw kitty image bytes, base64 already decoded, to `RGBA`.
///
/// - `f=24` is `RGB`, expanded to `RGBA` with alpha 255.
/// - `f=32` is `RGBA`.
/// - `f=100` is `PNG`.
#[must_use]
pub fn decode_kitty_raw(
    data: &[u8],
    format: u8,
    width: u32,
    height: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let w = width.max(1);
    let h = height.max(1);
    let px = (w as usize).checked_mul(h as usize)?;
    let decoded = match format {
        24 => {
            let want_rgb = px.checked_mul(3)?;
            // Reject absurd declared dimensions. The payload is capped, but a hostile
            // `s=`/`v=` header could still drive a huge allocation.
            if want_rgb > MAX_IMAGE_PAYLOAD {
                return None;
            }
            let mut rgb = data.to_vec();
            rgb.resize(want_rgb, 0);
            let rgba = rgb_to_rgba(&rgb, w, h)?;
            (w, h, rgba)
        }
        32 => {
            let want = px.checked_mul(4)?;
            if want > MAX_IMAGE_PAYLOAD {
                return None;
            }
            let mut out = data.to_vec();
            out.resize(want, 0);
            (w, h, out)
        }
        100 => crate::decode::decode_image(data)?,
        _ => return None,
    };
    Some(decoded)
}

/// Expands raw `RGB`, 3 bytes per pixel, into `RGBA`, 4 bytes per pixel,
/// alpha 255.
fn rgb_to_rgba(rgb: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    cfg_select! {
        feature = "format" => {
            let img = image::RgbImage::from_raw(width.max(1), height.max(1), rgb.to_vec())?;
            Some(image::DynamicImage::ImageRgb8(img).into_rgba8().into_raw())
        }
        feature = "std" => {
            let px = (width as usize).checked_mul(height as usize)?;
            let mut rgba = vec![0_u8; px * 4];
            crate::decode::expand_rgb_to_rgba(rgb, &mut rgba);
            Some(rgba)
        }
        _ => {
            let _ = (rgb, width, height);
            None
        }
    }
}

/// Decodes a kitty image by file path.
///
/// Payload is the base64-encoded path.
#[must_use]
pub fn decode_kitty_file(
    data: &[u8],
    format: u8,
    width: u32,
    height: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let path_bytes = bases::Base64::decode(data).ok()?;
    let path = compact_str::CompactString::from_utf8(&path_bytes).ok()?;
    let bytes = std::fs::read(path.as_str()).ok()?;
    decode_kitty_raw(&bytes, format, width, height)
}

/// Crops an `RGBA` raster to a source rectangle, `x`, `y`, `w`, `h`. `w=0`
/// or `h=0` means "to the edge". Clamped to the raster.
#[must_use]
pub(super) fn crop_rgba(
    rgba: &[u8],
    w: u32,
    h: u32,
    x: u32,
    y: u32,
    cw: u32,
    ch: u32,
) -> (u32, u32, Vec<u8>) {
    if x >= w || y >= h || rgba.is_empty() {
        return (0, 0, Vec::new());
    }
    let cw = if cw == 0 || x.saturating_add(cw) > w { w - x } else { cw };
    let ch = if ch == 0 || y.saturating_add(ch) > h { h - y } else { ch };
    let (w, x, y, cw, ch) = (w as usize, x as usize, y as usize, cw as usize, ch as usize);
    let mut out = Vec::with_capacity(cw.saturating_mul(ch).saturating_mul(4));
    for row in y..y + ch {
        let start = (row * w + x) * 4;
        let end = start + cw * 4;
        if end <= rgba.len() {
            out.extend_from_slice(&rgba[start..end]);
        }
    }
    (cw as u32, ch as u32, out)
}

#[cfg(test)]
mod parser_tests {

    use bases::Base64;
    use glam::UVec2;

    use super::crop_rgba;
    use crate::kitty::KittyParser;
    use crate::parser::{ImageCtx, ImageParser, ParseOutcome, ParsedImage};

    #[test]
    fn crop_rgba_clamps_overflowing_extent() {
        // `2x2` `RGBA`.
        let rgba = [255_u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        // `x=1`, `w=2`, disp_w=u32::MAX: `x + disp_w` would overflow u32 without
        // the saturating clamp; the crop must clamp to the raster edge.
        let (cw, ch, out) = crop_rgba(&rgba, 2, 2, 1, 0, u32::MAX, 0);
        assert_eq!((cw, ch), (1, 2));
        assert_eq!(out.len(), 2 * 4);
    }

    #[test]
    fn kitty_file_transmission_decodes() {
        // broot's default medium, `t=t`, with a base64 temp-file path holding
        // raw `RGBA`. Write the file, then drive the parser.
        let dir = std::env::temp_dir();
        let path = dir.join("jetfish_kitty_file_test.rgba");
        let rgba = [255_u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        std::fs::write(&path, rgba).unwrap();
        let b64 = Base64::encode(path.to_str().unwrap().as_bytes());
        let payload = format!("a=T,f=32,t=t,i=1,s=2,v=2;{b64}");

        let mut parser = KittyParser::default();
        let ctx = ImageCtx { cursor_col: 1, cursor_row: 1, screen_start: 0 };
        match parser.parse(payload.as_bytes(), b'G', ctx) {
            ParseOutcome::Handled(ParsedImage { image: Some(img), .. }) => {
                assert_eq!(img.size, UVec2::new(2, 2));
                assert_eq!(img.pixels.as_ref(), &rgba[..]);
            }
            other => panic!("unexpected {other:?}"),
        }
        std::fs::remove_file(&path).unwrap();
    }
}
