// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Image decode helpers shared by the `kitty` and `iterm2` decoders.

#![cfg_attr(
    feature = "format",
    allow(
        dead_code,
        reason = "the lightweight decoder is unused when a format backend is enabled"
    )
)]

use alloc::vec::Vec;

use vtty_simd::fearless_simd::prelude::*;
use vtty_simd::fearless_simd::{Simd, u8x16};
use vtty_simd::{Scanner, dispatch};

use crate::MAX_IMAGE_PAYLOAD;

/// Expands packed `RGB`, 3 bytes per pixel, into `RGBA`, 4 bytes per pixel,
/// alpha 255.
#[inline]
pub(crate) fn expand_rgb_to_rgba(rgb: &[u8], rgba: &mut [u8]) {
    debug_assert_eq!(rgb.len() / 3 * 4, rgba.len(), "rgba must be 4 bytes per RGB triplet");
    dispatch!(Scanner::DEFAULT.level, simd => expand_rgb_to_rgba_simd(simd, rgb, rgba));
}

/// Expands four pixels, 12 `RGB` bytes to 16 `RGBA` bytes, per simd iteration
/// via a byte-table shuffle. The `< 4`-pixel tail falls back to scalar.
#[inline(always)]
fn expand_rgb_to_rgba_simd<S: Simd>(simd: S, rgb: &[u8], rgba: &mut [u8]) {
    let indices = u8x16::from_slice(simd, &[0, 1, 2, 15, 3, 4, 5, 15, 6, 7, 8, 15, 9, 10, 11, 15]);
    let (src, src_tail) = rgb.as_chunks::<12>();
    let (dst, dst_tail) = rgba.as_chunks_mut::<16>();
    for (s, d) in src.iter().zip(dst) {
        let mut buf = [0_u8; 16];
        buf[..12].copy_from_slice(s);
        buf[15] = 255;
        let v = u8x16::from_slice(simd, &buf);
        simd.swizzle_dyn_u8x16(v, indices).store_slice(d);
    }
    for (o, i) in dst_tail.as_chunks_mut::<4>().0.iter_mut().zip(src_tail.as_chunks::<3>().0) {
        o[..3].copy_from_slice(i);
        o[3] = 255;
    }
}

/// Expands packed grayscale, 1 byte per pixel, into `RGBA`, 4 bytes/px, with
/// `alpha = 255`.
#[inline]
pub(crate) fn gray_to_rgba(gray: &[u8], rgba: &mut [u8]) {
    debug_assert_eq!(gray.len() * 4, rgba.len(), "rgba must be 4 bytes per gray byte");
    dispatch!(Scanner::DEFAULT.level, simd => gray_to_rgba_simd(simd, gray, rgba));
}

/// Converts four grayscale pixels, 4 bytes, to 16 `RGBA` bytes
/// per simd iteration.
#[inline(always)]
fn gray_to_rgba_simd<S: Simd>(simd: S, gray: &[u8], rgba: &mut [u8]) {
    let indices = u8x16::from_slice(simd, &[0, 0, 0, 15, 1, 1, 1, 15, 2, 2, 2, 15, 3, 3, 3, 15]);
    let (src, src_tail) = gray.as_chunks::<4>();
    let (dst, dst_tail) = rgba.as_chunks_mut::<16>();
    for (s, d) in src.iter().zip(dst) {
        let mut buf = [0_u8; 16];
        buf[..4].copy_from_slice(s);
        buf[15] = 255;
        let v = u8x16::from_slice(simd, &buf);
        simd.swizzle_dyn_u8x16(v, indices).store_slice(d);
    }
    for (o, gray) in dst_tail.as_chunks_mut::<4>().0.iter_mut().zip(src_tail) {
        o[..3].fill(*gray);
        o[3] = 255;
    }
}

/// Expands packed grayscale + alpha, 2 bytes per pixel, into `RGBA`, 4 bytes
/// per pixel.
#[inline]
pub(crate) fn gray_alpha_to_rgba(ga: &[u8], rgba: &mut [u8]) {
    debug_assert_eq!(ga.len() / 2 * 4, rgba.len(), "rgba must be 4 bytes per gray-alpha pair");
    dispatch!(Scanner::DEFAULT.level, simd => gray_alpha_to_rgba_simd(simd, ga, rgba));
}

/// Converts four grayscale + alpha pixels, 8 bytes, to 16 `RGBA` bytes
/// per simd iteration.
#[inline(always)]
fn gray_alpha_to_rgba_simd<S: Simd>(simd: S, ga: &[u8], rgba: &mut [u8]) {
    let indices = u8x16::from_slice(simd, &[0, 0, 0, 1, 2, 2, 2, 3, 4, 4, 4, 5, 6, 6, 6, 7]);
    let (src, src_tail) = ga.as_chunks::<8>();
    let (dst, dst_tail) = rgba.as_chunks_mut::<16>();
    for (s, d) in src.iter().zip(dst) {
        let mut buf = [0_u8; 16];
        buf[..8].copy_from_slice(s);
        let v = u8x16::from_slice(simd, &buf);
        simd.swizzle_dyn_u8x16(v, indices).store_slice(d);
    }
    for (o, i) in dst_tail.as_chunks_mut::<4>().0.iter_mut().zip(src_tail.as_chunks::<2>().0) {
        o[..3].fill(i[0]);
        o[3] = i[1];
    }
}

/// Decodes a `PNG` byte stream to `(width, height, RGBA8)` using the `png`
/// crate. kitten `icat` and iTerm2 inline images transmit `PNG`.
#[must_use]
pub(crate) fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    // Normalize palettes/tRNS/16-bit so only 8-bit `RGB`/`RGBA` remain.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let size = reader.output_buffer_size()?;
    if size > MAX_IMAGE_PAYLOAD {
        return None;
    }
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let raw = &buf[..info.buffer_size()];
    let px = (w as usize).checked_mul(h as usize)?;
    let mut rgba = vec![0; px * 4];
    match info.color_type {
        png::ColorType::Rgb => expand_rgb_to_rgba(raw, &mut rgba),
        png::ColorType::Rgba => rgba.copy_from_slice(raw),
        png::ColorType::Grayscale => gray_to_rgba(raw, &mut rgba),
        png::ColorType::GrayscaleAlpha => gray_alpha_to_rgba(raw, &mut rgba),
        _ => return None,
    }
    Some((w, h, rgba))
}

/// Decodes an image to `(width, height, RGBA8)`.
#[must_use]
pub(crate) fn decode_image(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    cfg_select! {
        feature = "format" => {
            let img = image::load_from_memory(bytes).ok()?;
            let (w, h) = (img.width(), img.height());
            let rgba = img.into_rgba8().into_raw();
            if rgba.len() > MAX_IMAGE_PAYLOAD {
                return None;
            }
            Some((w, h, rgba))
        }
        feature = "std" => decode_png(bytes),
        _ => {
            let _ = bytes;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_png, expand_rgb_to_rgba, gray_alpha_to_rgba, gray_to_rgba};

    fn xorshift_bytes() -> impl FnMut() -> u8 {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xff) as u8
        }
    }

    #[test]
    fn rgb_to_rgba_expands_and_pads() {
        for n in [0, 1, 2, 3, 4, 5, 16, 17, 100] {
            let rgb: Vec<u8> = (0..n * 3).map(|i| (i % 251) as u8).collect();
            let mut rgba = vec![0_u8; n * 4];
            expand_rgb_to_rgba(&rgb, &mut rgba);
            for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
                assert_eq!(&px[..3], &rgb[i * 3..i * 3 + 3]);
                assert_eq!(px[3], 255);
            }
        }
    }

    #[test]
    fn rgb_to_rgba_simd_matches_scalar() {
        // Deterministic xorshift64 byte stream.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xff) as u8
        };
        // Every tail length, then sizes that run the SIMD main loop.
        let mut sizes: Vec<usize> = (0..=20).collect();
        sizes.extend([64, 256, 1024, 4096, 100_000]);
        for n in sizes {
            let rgb: Vec<u8> = (0..n * 3).map(|_| next()).collect();
            let mut simd_out = vec![0_u8; n * 4];
            let mut scalar_out = vec![0_u8; n * 4];
            expand_rgb_to_rgba(&rgb, &mut simd_out);
            for (o, i) in scalar_out.as_chunks_mut::<4>().0.iter_mut().zip(rgb.as_chunks::<3>().0) {
                o[..3].copy_from_slice(i);
                o[3] = 255;
            }
            assert_eq!(simd_out, scalar_out, "RGB-RGBA mismatch at {n} px");
        }
    }

    #[test]
    fn rgb_to_rgba_simd_matches_scalar_on_cowboy() {
        // Real-world data, cowboy.png's `RGB` channels.
        let png = include_bytes!("../fixtures/cowboy.png");
        let (_, _, rgba) = decode_png(png).unwrap();
        let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
        for px in rgba.chunks(4) {
            rgb.extend_from_slice(&px[..3]);
        }
        let mut simd_out = vec![0_u8; rgb.len() / 3 * 4];
        let mut scalar_out = vec![0_u8; rgb.len() / 3 * 4];
        expand_rgb_to_rgba(&rgb, &mut simd_out);
        for (o, i) in scalar_out.as_chunks_mut::<4>().0.iter_mut().zip(rgb.as_chunks::<3>().0) {
            o[..3].copy_from_slice(i);
            o[3] = 255;
        }
        assert_eq!(simd_out, scalar_out, "RGB-RGBA mismatch on cowboy");
    }

    #[test]
    fn gray_to_rgba_simd_matches_scalar() {
        let mut next = xorshift_bytes();
        for n in [0, 1, 2, 3, 4, 5, 7, 11, 16, 100, 4096, 100_000] {
            let gray: Vec<u8> = (0..n).map(|_| next()).collect();
            let mut simd_out = vec![0_u8; n * 4];
            let mut scalar_out = vec![0_u8; n * 4];
            gray_to_rgba(&gray, &mut simd_out);
            for (o, g) in scalar_out.as_chunks_mut::<4>().0.iter_mut().zip(&gray) {
                o[..3].fill(*g);
                o[3] = 255;
            }
            assert_eq!(simd_out, scalar_out, "gray-RGBA mismatch at {n} px");
        }
    }

    #[test]
    fn gray_alpha_to_rgba_simd_matches_scalar() {
        let mut next = xorshift_bytes();
        for n in [0, 1, 2, 3, 4, 5, 7, 11, 16, 100, 4096, 100_000] {
            let ga: Vec<u8> = (0..n * 2).map(|_| next()).collect();
            let mut simd_out = vec![0_u8; n * 4];
            let mut scalar_out = vec![0_u8; n * 4];
            gray_alpha_to_rgba(&ga, &mut simd_out);
            for (o, i) in scalar_out.as_chunks_mut::<4>().0.iter_mut().zip(ga.as_chunks::<2>().0) {
                o[..3].fill(i[0]);
                o[3] = i[1];
            }
            assert_eq!(simd_out, scalar_out, "gray+alpha-RGBA mismatch at {n} px");
        }
    }

    #[test]
    fn decode_png_preserves_transparent_background() {
        // Transparent pixels decode as alpha=0, not opaque black.
        let png = include_bytes!("../fixtures/cowboy.png");
        let (w, h, rgba) = decode_png(png).unwrap();
        assert_eq!((w, h), (80, 80));
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0], "corner is transparent");
        let transparent = rgba.chunks(4).filter(|px| px[3] == 0).count();
        assert_eq!(transparent, 2370, "transparent pixels preserved");
    }

    #[test]
    fn decode_png_grayscale_and_alpha() {
        // `2x1` grayscale + alpha, gray is replicated into `RGB`, alpha preserved.
        let mut data = Vec::new();
        {
            let mut enc = png::Encoder::new(std::io::Cursor::new(&mut data), 2, 1);
            enc.set_color(png::ColorType::GrayscaleAlpha);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&[0, 255, 128, 0]).unwrap();
        }
        let (w, h, rgba) = decode_png(&data).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, [0, 0, 0, 255, 128, 128, 128, 0]);
    }
}
