// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Box-filter image resizing in simd, for the host's fixed-size texture
//! uploads.

use alloc::sync::Arc;

use vtty_simd::fearless_simd::prelude::*;
use vtty_simd::fearless_simd::{Simd, u8x16, u32x4};
use vtty_simd::{Scanner, dispatch};

/// Downscales `RGBA` pixels with a box filter to fit `max_w x max_h`,
/// preserving aspect. Alpha averages premultiplied. `None` when it already
/// fits.
#[must_use]
pub fn scale_down_rgba(
    pixels: &[u8],
    width: u32,
    height: u32,
    max_w: u32,
    max_h: u32,
) -> Option<(Arc<[u8]>, u32, u32)> {
    let (w, h, nw, nh) = crate::decode::scale_fit(width, height, max_w, max_h)?;
    let mut out = vec![0_u8; (nw * nh * 4) as usize];
    dispatch!(Scanner::DEFAULT.level, simd => scale_simd(simd, pixels, w, h, nw, nh, &mut out));
    Some((Arc::from(out), nw, nh))
}

/// Box-summed downscale. For every output pixel, averages the premultiplied
/// `RGBA` over the source box `[sx0..sx1) x [sy0..sy1)`, four pixels per simd
/// lane.
#[inline(always)]
fn scale_simd<S: Simd>(
    simd: S,
    pixels: &[u8],
    width: u32,
    height: u32,
    nw: u32,
    nh: u32,
    out: &mut [u8],
) {
    let mask = u32x4::splat(simd, 0xff);
    for dy in 0..nh {
        let sy0 = dy * height / nh;
        let sy1 = (dy + 1) * height / nh;
        for dx in 0..nw {
            let sx0 = dx * width / nw;
            let sx1 = (dx + 1) * width / nw;
            // Premultiplied channel sums. The four u32 lanes accumulate
            // four independent pixels; the scalar tail covers the rest.
            let mut r = u32x4::splat(simd, 0);
            let mut g = r;
            let mut b = r;
            let mut a = r;
            let mut tail = [0_u64; 4];
            for sy in sy0..sy1 {
                let row = &pixels[(sy * width) as usize * 4..];
                let mut sx = sx0;
                while sx + 4 <= sx1 {
                    let base = sx as usize * 4;
                    // One 16-byte load of four packed `RGBA` pixels, bitcast
                    // to four u32 lanes, little-endian `RGBA`.
                    let px = u8x16::from_slice(simd, &row[base..base + 16]).bitcast::<u32x4<S>>();
                    let alpha = (px >> 24) & mask;
                    r += (px & mask) * alpha;
                    g += ((px >> 8) & mask) * alpha;
                    b += ((px >> 16) & mask) * alpha;
                    a += alpha;
                    sx += 4;
                }
                for sx in sx..sx1 {
                    let idx = (sy as usize * width as usize + sx as usize) * 4;
                    let alpha = u64::from(pixels[idx + 3]);
                    tail[0] += u64::from(pixels[idx]) * alpha;
                    tail[1] += u64::from(pixels[idx + 1]) * alpha;
                    tail[2] += u64::from(pixels[idx + 2]) * alpha;
                    tail[3] += alpha;
                }
            }
            // Reduce the four lanes into the scalar tail.
            let sum_r = u64::from(r[0] + r[1] + r[2] + r[3]) + tail[0];
            let sum_g = u64::from(g[0] + g[1] + g[2] + g[3]) + tail[1];
            let sum_b = u64::from(b[0] + b[1] + b[2] + b[3]) + tail[2];
            let sum_a = u64::from(a[0] + a[1] + a[2] + a[3]) + tail[3];
            let area = u64::from((sy1 - sy0) * (sx1 - sx0));
            let oidx = ((dy * nw + dx) * 4) as usize;
            out[oidx] = sum_r.checked_div(sum_a).unwrap_or(0) as u8;
            out[oidx + 1] = sum_g.checked_div(sum_a).unwrap_or(0) as u8;
            out[oidx + 2] = sum_b.checked_div(sum_a).unwrap_or(0) as u8;
            out[oidx + 3] = (sum_a / area) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::scale_down_rgba;

    /// `2x2` image downscaled to fit `1x1` halves each axis.
    #[test]
    fn scales_down_and_averages_rgba() {
        // `2x2` opaque, red, green / blue, white.
        let px = [
            255, 0, 0, 255, //
            0, 255, 0, 255, //
            0, 0, 255, 255, //
            255, 255, 255, 255,
        ];
        let (out, w, h) = scale_down_rgba(&px, 2, 2, 1, 1).expect("must scale");
        assert_eq!((w, h), (1, 1));
        // Average of the four corners = (127, 127, 127), integer 510/4.
        assert_eq!(&out[..3], &[127, 127, 127]);
        assert_eq!(out[3], 255);
    }

    /// Already-fitting images return `None`, no resize.
    #[test]
    fn fits_images_are_untouched() {
        let px = [1, 2, 3, 4];
        assert!(scale_down_rgba(&px, 1, 1, 512, 512).is_none());
    }

    /// Wide image scales by width. The aspect ratio is preserved.
    #[test]
    fn wide_image_scales_to_max_width() {
        // `4x2` opaque green.
        let px = [0, 255, 0, 255].repeat(4 * 2);
        let (out, w, h) = scale_down_rgba(&px, 4, 2, 2, 512).expect("must scale");
        assert_eq!((w, h), (2, 1));
        // Both output pixels average the whole green row, opaque green.
        assert_eq!(&out[..4], &[0, 255, 0, 255]);
        assert_eq!(&out[4..], &[0, 255, 0, 255]);
    }

    /// Transparent pixels must not smear color into an opaque neighbour.
    #[test]
    fn transparent_pixels_do_not_smear() {
        // `2x1`, fully-transparent red next to opaque white.
        let px = [255, 0, 0, 0, 255, 255, 255, 255];
        let (out, w, h) = scale_down_rgba(&px, 2, 1, 1, 1).expect("must scale");
        assert_eq!((w, h), (1, 1));
        // Alpha-weighted color = white, the transparent red contributes 0.
        assert_eq!(&out[..3], &[255, 255, 255]);
        assert_eq!(out[3], 127); // (0 + 255) / 2
    }

    /// Simd path, a multi-row, non-4-multiple box, must match a naive
    /// scalar reference on an odd-sized downscale.
    #[test]
    fn simd_matches_scalar_reference() {
        let (w, h) = (7_u32, 5_u32);
        let mut px = vec![0_u8; (w * h * 4) as usize];
        for i in 0..(w * h) as usize {
            px[i * 4] = (i as u8).wrapping_mul(37);
            px[i * 4 + 1] = (i as u8).wrapping_mul(91);
            px[i * 4 + 2] = (i as u8).wrapping_mul(13);
            px[i * 4 + 3] = 255;
        }
        let (out, nw, nh) = scale_down_rgba(&px, w, h, 3, 2).expect("must scale");
        assert_eq!((nw, nh), (2, 2));
        // Naive box-filter reference, straight alpha, all opaque.
        for dy in 0..nh {
            let sy0 = dy * h / nh;
            let sy1 = (dy + 1) * h / nh;
            for dx in 0..nw {
                let sx0 = dx * w / nw;
                let sx1 = (dx + 1) * w / nw;
                let mut acc = [0_u64; 3];
                let mut count = 0_u64;
                for sy in sy0..sy1 {
                    for sx in sx0..sx1 {
                        let idx = ((sy * w + sx) * 4) as usize;
                        acc[0] += u64::from(px[idx]);
                        acc[1] += u64::from(px[idx + 1]);
                        acc[2] += u64::from(px[idx + 2]);
                        count += 1;
                    }
                }
                let oidx = ((dy * nw + dx) * 4) as usize;
                assert_eq!(out[oidx], (acc[0] / count) as u8, "r at ({dx},{dy})");
                assert_eq!(out[oidx + 1], (acc[1] / count) as u8, "g at ({dx},{dy})");
                assert_eq!(out[oidx + 2], (acc[2] / count) as u8, "b at ({dx},{dy})");
                assert_eq!(out[oidx + 3], 255, "a at ({dx},{dy})");
            }
        }
    }
}
