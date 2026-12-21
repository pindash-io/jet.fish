// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Image resizing through the `image` crate's triangle filter, for the host's
//! fixed-size texture uploads.

use alloc::sync::Arc;

use image::imageops::FilterType;

/// Downscales `RGBA` pixels to fit `max_w x max_h`, preserving aspect.
///
/// `None`
/// when already fitting.
#[must_use]
pub fn scale_down_rgba(
    pixels: &[u8],
    width: u32,
    height: u32,
    max_w: u32,
    max_h: u32,
) -> Option<(Arc<[u8]>, u32, u32)> {
    let (w, h, nw, nh) = crate::decode::scale_fit(width, height, max_w, max_h)?;
    let src = image::RgbaImage::from_raw(w, h, pixels.to_vec())?;
    let resized = image::imageops::resize(&src, nw, nh, FilterType::Triangle);
    Some((Arc::from(resized.into_raw()), nw, nh))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(&out[..3], &[128, 128, 128]);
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
}
