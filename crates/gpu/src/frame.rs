// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-frame state and helpers for the GPU frame build.
//!
//! The image-quad cache, change-detection hashes, and the grouped
//! scroll/viewport inputs.

use glam::{U16Vec2, Vec2};

use jetfish_engine::ImageQuad;
use jetfish_geometry::ScrollAnchor;
use jetfish_primitive::ImagePrimitive;

use crate::scroll::snapped_grid_h;

/// Cache of the last-uploaded image quads, keyed by the image hash.
///
/// `update_glyphs` re-uploads the texture only when the images change.
pub struct ImageCache {
    /// The image content hash.
    pub hash: u64,
    /// The uploaded image quads.
    pub quads: Vec<ImagePrimitive>,
}

/// Per-frame scroll/viewport state for [`crate::GpuState::update_glyphs`]. Grouped
/// so the call site names each fact instead of six positional scalars.
pub struct GlyphFrame {
    /// The sub-cell scroll offset.
    pub scroll_y: f32,
    /// The atlas generation the glyphs were resolved against.
    pub atlas_gen: u64,
    /// The cell height.
    pub cell_h: f32,
    /// Whether the viewport was cropped to the content.
    pub viewport_cropped: bool,
    /// True while the ALT screen is active (its fixed grid is stretched to
    /// fill the inner area; the MAIN screen must not be stretched).
    pub is_alt: bool,
    /// The scroll anchor mode.
    pub anchor: ScrollAnchor,
    /// Whether the content exceeds the viewport.
    pub content_overflows: bool,
    /// A TUI just exited; hold the content position (don't re-glue to the
    /// bottom) but follow the sub-cell remainder.
    pub post_tui: bool,
    /// The window padding offset (left/top, logical px).
    pub padding: Vec2,
    /// The grid (inner) size in physical px.
    ///
    /// The padded content bounds for the bottom-anchored shift.
    pub inner: Vec2,
}

/// The post-TUI hold shift.
///
/// Keep the grid glued to the bottom edge (the sub-cell remainder) only while
/// the raw buffer still overflows the viewport. A TUI that erased itself
/// (fzf/zi) leaves a short buffer, which must stay top-anchored: an
/// unconditional remainder pushes it down by nearly a full cell (the post-zi
/// blank-on-top row).
pub fn post_tui_shift(inner_h: f32, cell_h: f32, overflows: bool) -> f32 {
    if overflows {
        (inner_h - snapped_grid_h(inner_h, cell_h)).max(0.0)
    } else {
        0.0
    }
}

/// Fast byte hash for change-detection (not cryptographic).
pub fn buf_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Always 1.0: the ALT-screen vertical stretch is disabled. Glyph and cell
/// sizes stay fixed on resize; the sub-cell margin is a gap at the bottom.
/// Shared by the render and click paths.
pub const fn alt_grid_vscale(inner_h: f32, cell_h: f32, is_top: bool, scrolled: bool) -> f32 {
    let _ = (inner_h, cell_h, is_top, scrolled);
    1.0
}

/// Always 1.0 (the grid vertical stretch is disabled).
#[inline]
pub const fn grid_vscale(
    is_alt: bool,
    inner_h: f32,
    cell_h: f32,
    is_top: bool,
    scrolled: bool,
) -> f32 {
    if is_alt {
        alt_grid_vscale(inner_h, cell_h, is_top, scrolled)
    } else {
        1.0
    }
}

/// Upload images into the image texture and return their quads. Images are
/// scaled down (box-filtered) to fit the texture; the display quad keeps its
/// original size, so an oversized image loses resolution, not placement.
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
        let (pixels, w, h) =
            jetfish_image::scale_down_rgba(&img.pixels, img.width, img.height, max_w, max_h - y)
                .unwrap_or_else(|| (img.pixels.clone(), img.width, img.height));
        if w > max_w || h > max_h - y {
            break;
        }
        let w = w as usize;
        let h = h as usize;
        // RGBA passthrough with 256-aligned row stride (wgpu `write_texture`).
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
            wgpu::Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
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
