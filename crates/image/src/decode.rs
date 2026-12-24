// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Image decode and resize helpers shared by the protocol decoders.

#[cfg(any(feature = "kitty", feature = "iterm2"))]
use alloc::vec::Vec;

/// The maximum kitty-graphics/Sixel payload, 64 MiB.
pub const MAX_IMAGE_PAYLOAD: usize = 64 * 1024 * 1024;

/// Returns the aspect-preserving downscale for a `width x height` image to
/// fit `max_w x max_h`, `(w, h, nw, nh)`. `None` when the source already
/// fits.
#[cfg(any(
    feature = "simple",
    feature = "png",
    feature = "jpeg",
    feature = "gif",
    feature = "webp"
))]
#[must_use]
pub(crate) fn scale_fit(
    width: u32,
    height: u32,
    max_w: u32,
    max_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    let w = width.max(1);
    let h = height.max(1);
    let scale = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
    if scale >= 1.0 {
        return None;
    }
    let nw = (w as f32 * scale).floor().max(1.0) as u32;
    let nh = (h as f32 * scale).floor().max(1.0) as u32;
    Some((w, h, nw, nh))
}

/// Decodes an image to `(width, height, RGBA8)`.
#[cfg(any(feature = "kitty", feature = "iterm2"))]
#[must_use]
pub(crate) fn decode_image(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    cfg_select! {
        feature = "simple" => crate::simple::decode::decode_png(bytes),
        any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp") => {
            let img = image::load_from_memory(bytes).ok()?;
            let (w, h) = (img.width(), img.height());
            let rgba = img.into_rgba8().into_raw();
            if rgba.len() > MAX_IMAGE_PAYLOAD {
                return None;
            }
            Some((w, h, rgba))
        }
        _ => {
            let _ = bytes;
            None
        }
    }
}

/// Expands raw `RGB`, 3 bytes per pixel, into `RGBA`, 4 bytes per pixel,
/// alpha 255.
#[cfg(feature = "kitty")]
#[must_use]
pub(crate) fn rgb_to_rgba(rgb: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    cfg_select! {
        feature = "simple" => {
            let px = (width as usize).checked_mul(height as usize)?;
            let mut rgba = vec![0_u8; px * 4];
            crate::simple::decode::rgb_to_rgba(rgb, &mut rgba);
            Some(rgba)
        }
        any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp") => {
            let img = image::RgbImage::from_raw(width.max(1), height.max(1), rgb.to_vec())?;
            Some(image::DynamicImage::ImageRgb8(img).into_rgba8().into_raw())
        }
        _ => {
            let _ = (rgb, width, height);
            None
        }
    }
}
