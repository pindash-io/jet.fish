// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Vertex types, buffer layouts and the per-frame vertex builders.

use std::mem::{offset_of, size_of};

use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use jetfish_primitive::{CURSOR_PAGE, ImagePrimitive, Primitive};

/// An atlas glyph, with its packed UV origin and kind, its packed atlas size,
/// and its ink and per-glyph background colors.
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct GlyphVertex {
    /// The glyph origin, physical px.
    pub pos: Vec2,
    /// The width and height.
    pub size: Vec2,
    /// The ink color, `pack_color`.
    pub fg: u32,
    /// The per-glyph background, `pack_color`.
    pub bg: u32,
    /// The atlas UV origin and kind, packed.
    pub uv_packed: u32,
    /// The atlas size, packed.
    pub atlas_size_packed: u32,
    /// The atlas array layer, the page.
    pub page: u32,
}

/// A shape, with its position, size, color and kind. It has neither an atlas
/// nor a per-glyph background.
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct PathVertex {
    /// The origin, physical px.
    pub pos: Vec2,
    /// The width and height.
    pub size: Vec2,
    /// The color, `0xRRGGBBAA`, reversed by the shader's `unpack_rgba`.
    pub color: u32,
    /// The shape kind, 0 rect, 1 rounded, 2 curly.
    pub kind: u32,
}

/// An image, with its position, size and the texture rectangle it samples.
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct ImageVertex {
    /// The origin, physical px.
    pub pos: Vec2,
    /// The width and height.
    pub size: Vec2,
    /// The texture UV origin, packed.
    pub uv_packed: u32,
    /// The texture UV size, packed.
    pub uv_size_packed: u32,
}

/// Packs a texture origin and, for glyphs, the kind, 14 bits per coordinate.
#[must_use]
#[inline]
pub const fn pack_uv(x: u32, y: u32, kind: u32) -> u32 {
    x | (y << 14) | (kind << 29)
}

/// The per-frame vertex-build scratch, holding both vertex buffers and
/// the per-draw index ranges, reused across frames.
#[derive(Default)]
pub struct VertexScratch {
    /// The path-shape vertices, under / over the glyphs.
    pub path_vertices: Vec<PathVertex>,
    /// The atlas glyph vertices.
    pub glyph_vertices: Vec<GlyphVertex>,
    /// The path draw ranges `(start, count)` per draw call: under, cursor, over.
    pub path_ranges: Vec<(u32, u32)>,
    /// The three path z-order buckets, filled by `build_vertices`.
    pub(crate) path_buckets: [Vec<PathVertex>; 3],
}

/// Returns the max of `g.pos.y + g.size.y` across glyphs, a SIMD max
/// reduction.
#[must_use]
pub fn glyph_max_bottom(glyphs: &[Primitive]) -> f32 {
    use fearless_simd::prelude::*;
    use fearless_simd::{Level, Simd, dispatch};

    #[inline(always)]
    fn inner<S: Simd>(simd: S, glyphs: &[Primitive]) -> f32 {
        let mut acc = S::f32s::splat(simd, 0.0);
        let mut chunks = glyphs.chunks_exact(S::f32s::LEN);
        for chunk in &mut chunks {
            let mut v = S::f32s::splat(simd, 0.0);
            for (lane, g) in chunk.iter().enumerate() {
                v[lane] = g.pos().y + g.size().y;
            }
            acc = acc.max(v);
        }
        let mut max = acc.reduce_max();
        for g in chunks.remainder() {
            max = max.max(g.pos().y + g.size().y);
        }
        max
    }

    let level = Level::try_detect().unwrap_or(Level::baseline());
    dispatch!(level, simd => inner(simd, glyphs))
}

/// Builds the image-pipeline vertex buffer.
pub fn build_image_vertices(images: &[ImagePrimitive], vertices: &mut Vec<ImageVertex>) {
    vertices.clear();
    vertices.extend(images.iter().map(|img| ImageVertex {
        pos: img.pos,
        size: img.size,
        uv_packed: pack_uv(u32::from(img.uv_pos.x), u32::from(img.uv_pos.y), 0),
        uv_size_packed: u32::from(img.uv_size.x) | (u32::from(img.uv_size.y) << 16),
    }));
}

/// Builds both vertex buffers, path shapes in z-order and glyphs in cell order.
#[fastrace::trace]
pub fn build_vertices(primitives: &[Primitive], scratch: &mut VertexScratch) {
    let VertexScratch { path_vertices, glyph_vertices, path_ranges, path_buckets } = scratch;
    path_vertices.clear();
    glyph_vertices.clear();
    path_ranges.clear();
    for bucket in path_buckets.iter_mut() {
        bucket.clear();
    }
    for prim in primitives {
        match prim {
            Primitive::Path(p) => {
                // page 0 under, the cursor page in the middle, everything else,
                // the UI overlay over the glyphs.
                let bucket = match p.page_index {
                    0 => 0,
                    CURSOR_PAGE => 1,
                    _ => 2,
                };
                path_buckets[bucket].push(PathVertex {
                    pos: p.pos,
                    size: p.size,
                    color: p.color,
                    kind: p.shape.kind(),
                });
            }
            Primitive::Glyph(g) => {
                glyph_vertices.push(GlyphVertex {
                    pos: g.pos,
                    size: g.size,
                    fg: g.color,
                    bg: g.bg_color,
                    uv_packed: pack_uv(
                        u32::from(g.atlas_pos.x),
                        u32::from(g.atlas_pos.y),
                        g.kind.kind(),
                    ),
                    atlas_size_packed: u32::from(g.atlas_size.x)
                        | (u32::from(g.atlas_size.y) << 16),
                    page: g.page_index,
                });
            }
            _ => {}
        }
    }
    let under = path_buckets[0].len() as u32;
    let cursor = path_buckets[1].len() as u32;
    let over = path_buckets[2].len() as u32;
    path_vertices.extend_from_slice(&path_buckets[0]);
    path_vertices.extend_from_slice(&path_buckets[1]);
    path_vertices.extend_from_slice(&path_buckets[2]);
    path_ranges.push((0, under));
    path_ranges.push((under, cursor));
    path_ranges.push((under + cursor, over));
}

/// Creates a vertex buffer, padding a zero vertex.
#[must_use]
pub fn create_vertex_buffer<T: Pod>(device: &wgpu::Device, byte_len: usize) -> wgpu::Buffer {
    // wgpu rejects an empty vertex buffer, so pad to at least one vertex; the
    // draw path's `count == 0` guard never draws it.
    let size = byte_len.max(size_of::<T>()) as u64;
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glyph vertices"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The glyph vertex buffer layout.
#[must_use]
pub const fn glyph_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: size_of::<GlyphVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(GlyphVertex, pos) as wgpu::BufferAddress,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(GlyphVertex, size) as wgpu::BufferAddress,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(GlyphVertex, fg) as wgpu::BufferAddress,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(GlyphVertex, bg) as wgpu::BufferAddress,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(GlyphVertex, uv_packed) as wgpu::BufferAddress,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(GlyphVertex, atlas_size_packed) as wgpu::BufferAddress,
                shader_location: 5,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(GlyphVertex, page) as wgpu::BufferAddress,
                shader_location: 6,
            },
        ],
    }
}

/// The path vertex buffer layout.
#[must_use]
pub const fn path_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: size_of::<PathVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(PathVertex, pos) as wgpu::BufferAddress,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(PathVertex, size) as wgpu::BufferAddress,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(PathVertex, color) as wgpu::BufferAddress,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(PathVertex, kind) as wgpu::BufferAddress,
                shader_location: 3,
            },
        ],
    }
}

/// The image vertex buffer layout.
#[must_use]
pub const fn image_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: size_of::<ImageVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(ImageVertex, pos) as wgpu::BufferAddress,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(ImageVertex, size) as wgpu::BufferAddress,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(ImageVertex, uv_packed) as wgpu::BufferAddress,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: offset_of!(ImageVertex, uv_size_packed) as wgpu::BufferAddress,
                shader_location: 3,
            },
        ],
    }
}

#[cfg(test)]
mod tests;
