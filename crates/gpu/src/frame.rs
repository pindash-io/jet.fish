// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-frame state for the GPU frame build.
//!
//! Image-quad cache, the change-detection hashes, and the scroll/viewport
//! inputs.

use glam::{U16Vec2, Vec2};
use jetfish_engine::ImageQuad;
use jetfish_geometry::ScrollAnchor;
use jetfish_primitive::ImagePrimitive;

use crate::scroll::snapped_grid_h;

/// The last-uploaded image quads, keyed by image hash.
pub struct ImageCache {
    /// The image content hash.
    pub hash: u64,
    /// The uploaded image quads.
    pub quads: Vec<ImagePrimitive>,
}

/// The per-frame scroll and viewport state.
#[derive(Clone, Copy)]
pub struct GlyphFrame {
    /// The sub-cell scroll offset.
    pub scroll_y: f32,
    /// The atlas generation the glyphs were resolved against.
    pub atlas_gen: u64,
    /// The cell height.
    pub cell_h: f32,
    /// Whether the viewport was cropped to the content.
    pub viewport_cropped: bool,
    /// True while the ALT screen is active. The grid vertical stretch is
    /// disabled.
    pub is_alt: bool,
    /// The scroll anchor mode.
    pub anchor: ScrollAnchor,
    /// Whether the content exceeds the viewport.
    pub content_overflows: bool,
    /// TUI just exited. Hold the content position, don't re-glue to the bottom,
    /// but follow the sub-cell remainder.
    pub post_tui: bool,
    /// The window padding offset, left/top, logical px.
    pub padding: Vec2,
    /// The grid, inner size in physical px: the padded content bounds for
    /// the bottom-anchored shift.
    pub inner: Vec2,
}

/// Keeps the grid glued to the bottom only while the buffer overflows;
/// a short buffer, a TUI that erased itself stays top-anchored.
#[must_use]
pub fn post_tui_shift(inner_h: f32, cell_h: f32, overflows: bool) -> f32 {
    if overflows { (inner_h - snapped_grid_h(inner_h, cell_h)).max(0.0) } else { 0.0 }
}

/// Returns a fast byte hash for change-detection.
#[must_use]
pub fn buf_hash(bytes: &[u8]) -> u64 {
    use core::hash::Hasher;
    let mut h = jetfish_protocol::new_hasher();
    h.write(bytes);
    h.finish()
}

/// Returns `1.0` always.
#[must_use]
pub const fn alt_grid_vscale(inner_h: f32, cell_h: f32, is_top: bool, scrolled: bool) -> f32 {
    let _ = (inner_h, cell_h, is_top, scrolled);
    1.0
}

/// Returns `1.0`, the grid vertical stretch is disabled.
#[must_use]
#[inline]
pub const fn grid_vscale(
    is_alt: bool,
    inner_h: f32,
    cell_h: f32,
    is_top: bool,
    scrolled: bool,
) -> f32 {
    if is_alt { alt_grid_vscale(inner_h, cell_h, is_top, scrolled) } else { 1.0 }
}

/// Uploads images into the texture and returns their quads, scaling
/// an oversized one down to fit and losing resolution rather than placement.
pub fn upload_images(
    queue: &wgpu::Queue,
    image_texture: &wgpu::Texture,
    images: &[ImageQuad],
) -> Vec<ImagePrimitive> {
    if !images.is_empty() {
        log::info!(target:
            "image",
            "upload {} image(s) rect=({:.0},{:.0} {:.0}x{:.0})",
            images.len(),
            images[0].x,
            images[0].y,
            images[0].w,
            images[0].h,
        );
    }
    let max_w = image_texture.size().width;
    let max_h = image_texture.size().height;
    let mut quads = Vec::new();
    let mut y = 0_u32;
    for img in images {
        if y >= max_h {
            break;
        }
        let (pixels, w, h) = match jetfish_image::simple::scale_down_rgba(
            &img.pixels,
            img.width,
            img.height,
            max_w,
            max_h - y,
        ) {
            Some(scaled) => scaled,
            None => (img.pixels.clone(), img.width, img.height),
        };
        if w > max_w || h > max_h - y {
            break;
        }
        let w = w as usize;
        let h = h as usize;
        // RGBA passthrough with 256-aligned row stride, wgpu `write_texture`.
        let row_bytes = (w * 4).next_multiple_of(256);
        let mut rgba = vec![0_u8; row_bytes * h];
        for py in 0..h {
            let src = py * w * 4;
            let dst = py * row_bytes;
            let n = w * 4;
            rgba[dst..dst + n].copy_from_slice(&pixels[src..src + n]);
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: image_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes as u32),
                rows_per_image: Some(h as u32),
            },
            wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        );
        quads.push(ImagePrimitive::new(
            Vec2::new(img.x, img.y),
            Vec2::new(img.w, img.h),
            U16Vec2::new(0, y as u16),
            U16Vec2::new(w as u16, h as u16),
        ));
        y += h as u32;
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::{buf_hash, post_tui_shift};

    #[test]
    fn short_buffer_stays_top_anchored_after_a_tui_exits() {
        // The sub-cell remainder, 28px here must not push a short buffer down.
        assert_eq!(post_tui_shift(1036.0, 36.0, false), 0.0);
    }

    #[test]
    fn overflowing_buffer_holds_the_bottom_glue_after_a_tui_exits() {
        assert_eq!(post_tui_shift(1036.0, 36.0, true), 28.0);
        assert_eq!(post_tui_shift(1008.0, 36.0, true), 0.0);
    }

    #[test]
    fn buf_hash_is_deterministic_and_distinguishes_content() {
        assert_eq!(buf_hash(b"cursor on"), buf_hash(b"cursor on"));
        assert_ne!(buf_hash(b"cursor on"), buf_hash(b"cursor off"));
        assert_ne!(buf_hash(&[0_u8; 4]), buf_hash(&[1_u8; 4]));
    }
}
