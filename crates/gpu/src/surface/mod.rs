// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-surface renderer, view background, scroll, and vertex buffers.

use std::sync::Arc;

use glam::{Vec2, Vec4};
use jetfish_engine::ImageQuad;
use jetfish_geometry::RectExt;
use jetfish_globals::Phase;
use jetfish_primitive::Primitive;
use jetfish_text::Raster;
use vello_cpu::Pixmap;

use crate::config::msaa_samples;
use crate::frame::{GlyphFrame, ImageCache, grid_vscale, post_tui_shift, upload_images};
use crate::pipeline::{
    ImageVertex, PathVertex, VertexScratch, ViewUniform, build_image_vertices, build_vertices,
    create_vertex_buffer, create_view_buf, glyph_max_bottom, upload_atlas,
};
use crate::scroll::{ScrollAnchor, YShift, compute_y_shift, snapped_grid_h};
use crate::state::{GpuState, SharedAtlas};

/// The consecutive small-scratch frames before `shrink_to_fit` runs.
const SHRINK_FRAMES: u32 = 16;

/// The per-surface renderer, holding the view background, the scroll state,
/// and the vertex and selection buffers.
pub struct SurfaceRender {
    /// The background color, set by `OSC 11`.
    bg: [f32; 4],
    /// The per-surface view uniform, buffer + group-0 bind group, created
    /// when the surface attaches to the GPU.
    view: Option<SurfaceView>,
    /// The blink state `update_glyphs` uploaded against, and `render` draws
    /// the same buffer.
    blink_state: usize,
    /// The number of image vertices in the shared image buffer.
    image_vertex_count: u32,
    selection_vertex_count: u32,
    selection_vertex_scratch: Vec<PathVertex>,
    /// The selection tint, packed `0xRRGGBBAA`.
    selection_color: u32,
    /// The number of under-text image vertices, z < 0, drawn before the glyphs.
    under_image_vertex_count: u32,
    /// The cache of the last-uploaded image glyphs, keyed by the image hash.
    image_cache: Option<ImageCache>,

    // Per-frame vertex-build scratch. `path_ranges` = [under, cursor, over];
    // `glyph_page_ranges` = per atlas page.
    vertex_scratch: VertexScratch,

    /// The last glyph y-shift, bottom-anchor/fractional scroll, reused by
    /// the selection-only update path.
    last_y_shift: f32,
    /// The padding offset used for the last selection build, physical px.
    last_pad: Vec2,
    /// The vertical grid stretch for the fixed ALT-screen grid, 1.0 = none.
    last_vscale: f32,

    /// The per-frame scratch buffers, reused across frames.
    visible_scratch: Vec<Primitive>,
    image_vertex_scratch: Vec<ImageVertex>,

    /// Set when any GPU buffer or texture was rewritten since the last frame.
    pub needs_render: bool,

    /// The consecutive small-scratch frames. Past [`SHRINK_FRAMES`] the `Vec`s
    /// are `shrink_to_fit`, reclaiming a one-off resize burst.
    scratch_shrink_counter: u32,

    /// The damage-tracking key for the glyph clip -> sort -> build pipeline.
    clip_cache: Option<ClipCache>,
}

/// The damage-tracking key for the glyph clip -> sort -> build pipeline.
struct ClipCache {
    glyphs: Arc<Vec<Primitive>>,
    y_shift: f32,
    vscale: f32,
    pad: Vec2,
    inner: Vec2,
    ui: Vec<Primitive>,
}

impl ClipCache {
    /// True when the cached clip -> build result is still valid for this frame.
    ///
    /// `y_shift` is part of the key: a sub-cell scroll changes it while the
    /// content may be identical, and a stale hit would reuse vertices at the
    /// old offset.
    fn matches(
        &self,
        glyphs: &Arc<Vec<Primitive>>,
        y_shift: f32,
        vscale: f32,
        pad: Vec2,
        inner: Vec2,
        ui: &[Primitive],
    ) -> bool {
        Arc::ptr_eq(&self.glyphs, glyphs)
            && self.y_shift == y_shift
            && self.vscale == vscale
            && self.pad == pad
            && self.inner == inner
            && self.ui == ui
    }
}

/// The per-surface view uniform resources, the buffer and the group-0 bind
/// group that also binds the shared globals buffer.
pub struct SurfaceView {
    buf: wgpu::Buffer,
    bg: wgpu::BindGroup,
}

impl SurfaceRender {
    /// Builds a surface's CPU-side state. Vertex data is uploaded into
    /// the shared window buffers on the first [`SurfaceRender::update_glyphs`].
    #[must_use]
    pub fn create(bg: [f32; 4]) -> Self {
        Self {
            bg,
            view: None,
            blink_state: 0,
            image_vertex_count: 0,
            selection_vertex_count: 0,
            selection_vertex_scratch: Vec::new(),
            selection_color: 0,
            under_image_vertex_count: 0,
            image_cache: None,
            vertex_scratch: VertexScratch::default(),
            last_y_shift: 0.0,
            last_pad: Vec2::ZERO,
            last_vscale: 1.0,
            visible_scratch: Vec::new(),
            image_vertex_scratch: Vec::new(),
            needs_render: true,
            scratch_shrink_counter: 0,
            clip_cache: None,
        }
    }

    /// Creates the per-surface view buffer + group-0 bind group, lazily, once the
    /// surface attaches to the GPU.
    pub fn init_view(&mut self, gpu: &GpuState) {
        let view = ViewUniform::new(Vec2::ZERO, 0.0);
        let buf = create_view_buf(&gpu.device, &view);
        let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewport bg"),
            layout: &gpu.viewport_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: gpu.globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: buf.as_entire_binding() },
            ],
        });
        self.view = Some(SurfaceView { buf, bg });
    }

    /// Rewrites the per-surface view, matrix + viewport for a new size or scale.
    pub fn update_view(&mut self, gpu: &GpuState, surface_size: Vec2) {
        let view = ViewUniform::new(surface_size, self.last_y_shift);
        if let Some(v) = &self.view {
            gpu.queue.write_buffer(&v.buf, 0, bytemuck::bytes_of(&view));
        }
        self.needs_render = true;
    }

    /// Updates the default background, set by `OSC 11`, for the render-pass clear.
    pub fn set_bg(&mut self, bg: [f32; 4]) {
        if self.bg == bg {
            return;
        }
        self.bg = bg;
        self.needs_render = true;
    }
}

mod glyphs;

impl SurfaceRender {
    /// Rebuilds only the selection buffer, reusing the last glyph transform.
    pub fn update_selection_only(&mut self, gpu: &mut GpuState, selection: &[Primitive]) {
        self.build_selection(gpu, selection, self.last_pad, self.last_vscale);
        self.needs_render = true;
    }

    /// Builds and uploads the selection vertices, a few dozen rects instead
    /// of the whole glyph buffer on every mouse move.
    pub(super) fn build_selection(
        &mut self,
        gpu: &mut GpuState,
        selection: &[Primitive],
        pad: Vec2,
        vscale: f32,
    ) {
        self.selection_vertex_scratch.clear();
        self.selection_vertex_count = 0;
        if selection.is_empty() {
            return;
        }
        // The selection color rides in its vertices, so only the rects move.
        self.selection_color = selection[0].path().map_or(self.selection_color, |p| p.color);
        for g in selection {
            let (mut pos, mut size) = (g.pos(), g.size());
            offset_quad(&mut pos, &mut size, vscale, pad);
            let kind = g.path().map_or(0, |p| p.shape.kind());
            self.selection_vertex_scratch.push(PathVertex {
                pos,
                size,
                color: self.selection_color,
                kind,
            });
        }
        let bytes = bytemuck::cast_slice(&self.selection_vertex_scratch);
        if gpu.selection_vertex_buf.size() < bytes.len() as u64 {
            gpu.selection_vertex_buf = create_vertex_buffer::<PathVertex>(&gpu.device, bytes.len());
        }
        gpu.queue.write_buffer(&gpu.selection_vertex_buf, 0, bytes);
        self.selection_vertex_count = self.selection_vertex_scratch.len() as u32;
    }

    /// Binds the image pipeline and draws a vertex range of `image_vertex_buf`.
    fn draw_images(
        &self,
        gpu: &GpuState,
        p: &mut wgpu::RenderPass<'_>,
        range: std::ops::Range<u32>,
    ) {
        p.set_pipeline(&gpu.pipeline.image_pipeline);
        p.set_bind_group(1, &gpu.image_bg, &[]);
        p.set_vertex_buffer(0, gpu.image_vertex_buf.slice(..));
        p.draw(0..4, range);
    }

    /// Binds the path pipeline and draws one `path_vertex_buf` range, which
    /// the under-text and over-text overlays share.
    fn draw_path_range(
        &self,
        gpu: &GpuState,
        p: &mut wgpu::RenderPass<'_>,
        range: Option<&(u32, u32)>,
    ) {
        if let Some(&(start, count)) = range
            && count > 0
        {
            p.set_pipeline(&gpu.pipeline.path_pipeline);
            let state = self.blink_state;
            p.set_vertex_buffer(0, gpu.path_vertex_buf[state].slice(..));
            p.draw(0..4, start..start + count);
        }
    }

    /// Renders glyphs straight to the swapchain via an MSAA resolve.
    #[fastrace::trace]
    pub fn render(
        &self,
        gpu: &GpuState,
        swapchain_tex: &wgpu::Texture,
        msaa_tex: Option<&wgpu::Texture>,
        rect: Vec4,
        clear: bool,
    ) {
        let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        // Clamp the scissor to the swapchain: a live resize can reconfigure it
        // before winit reports the size, and `set_scissor_rect` would panic.
        let tex_w = swapchain_tex.width() as f32;
        let tex_h = swapchain_tex.height() as f32;
        // Clamp the position and size independently so position + size stays
        // inside the swapchain.
        let tex = Vec2::new(tex_w, tex_h);
        let pos = rect.pos().clamp(Vec2::ZERO, tex);
        let size = rect.size().clamp(Vec2::ZERO, tex - pos);
        let rect = Vec4::from_parts(pos, size);

        let has_glyphs = !self.vertex_scratch.glyph_vertices.is_empty();
        let has_images = self.image_vertex_count > 0;
        log::trace!(target:
            "atlas",
            "render has_glyphs={has_glyphs} glyphs={} atlas={}",
            self.vertex_scratch.glyph_vertices.len(),
            jetfish_globals::lock(&gpu.atlas).bg.is_some(),
        );
        log::trace!(target:
            "render",
            "rect={}x{}+{}x{} tex={}x{} clear={} bg=({:.3},{:.3},{:.3},{:.3})",
            rect.x,
            rect.y,
            rect.z,
            rect.w,
            swapchain_tex.width(),
            swapchain_tex.height(),
            clear,
            self.bg[0],
            self.bg[1],
            self.bg[2],
            self.bg[3],
        );
        let swap_view = swapchain_tex.create_view(&wgpu::TextureViewDescriptor::default());
        // Single-sample: such a texture cannot be a resolve source, and there
        // is no full-window MSAA target to allocate.
        let msaa_view = if msaa_samples() > 1 {
            msaa_tex.map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()))
        } else {
            None
        };

        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glyph pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: msaa_view.as_ref().unwrap_or(&swap_view),
                    resolve_target: msaa_view.as_ref().map(|_| &swap_view),
                    ops: wgpu::Operations {
                        load: if clear {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: self.bg[0] as f64,
                                g: self.bg[1] as f64,
                                b: self.bg[2] as f64,
                                // Opaque: alpha 0 showed the desktop through.
                                a: self.bg[3] as f64,
                            })
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            p.set_viewport(rect.x, rect.y, rect.z, rect.w, 0.0, 1.0);
            p.set_scissor_rect(rect.x as u32, rect.y as u32, rect.z as u32, rect.w as u32);
            // Group 0 binds the window globals, binding 0 + this surface's
            // view, binding 1.
            if let Some(v) = &self.view {
                p.set_bind_group(0, &v.bg, &[]);
            }
            // Under-text image pass, z < 0, before the glyphs
            if has_images && self.under_image_vertex_count > 0 {
                self.draw_images(gpu, &mut p, 0..self.under_image_vertex_count);
            }
            // Path-under: solid rects, bg, cell backgrounds
            self.draw_path_range(gpu, &mut p, self.vertex_scratch.path_ranges.first());

            // Selection tint, path rects in their own buffer
            if self.selection_vertex_count > 0 {
                p.set_pipeline(&gpu.pipeline.path_pipeline);
                p.set_vertex_buffer(0, gpu.selection_vertex_buf.slice(..));
                p.draw(0..4, 0..self.selection_vertex_count);
            }

            // Path-cursor: the cursor quads, over the tint, under the text
            self.draw_path_range(gpu, &mut p, self.vertex_scratch.path_ranges.get(1));

            // Glyph, text: one draw for every page, the atlas is a texture array.
            if has_glyphs {
                p.set_pipeline(&gpu.pipeline.glyph_pipeline);
                let state = self.blink_state;
                p.set_vertex_buffer(0, gpu.glyph_vertex_buf[state].slice(..));
                let atlas = jetfish_globals::lock(&gpu.atlas);
                if let Some(bg) = &atlas.bg {
                    p.set_bind_group(1, bg, &[]);
                    p.draw(0..4, 0..self.vertex_scratch.glyph_vertices.len() as u32);
                }
            }

            // Path-over: UI overlay, scrollbar / split dividers
            self.draw_path_range(gpu, &mut p, self.vertex_scratch.path_ranges.get(2));
            // Over-text image pass, `z >= 0`, after the glyphs
            if has_images && self.under_image_vertex_count < self.image_vertex_count {
                self.draw_images(
                    gpu,
                    &mut p,
                    self.under_image_vertex_count..self.image_vertex_count,
                );
            }
        }

        gpu.queue.submit(std::iter::once(enc.finish()));
    }
}

/// Offsets a quad's origin and size into surface coords: scale y by
/// `vscale`, then shift by the padding and the auto-scroll `y_shift`.
#[inline]
fn offset_quad(pos: &mut Vec2, size: &mut Vec2, vscale: f32, pad: Vec2) {
    if vscale != 1.0 {
        pos.y *= vscale;
        size.y *= vscale;
    }
    pos.x += pad.x;
    pos.y += pad.y;
}

/// Uploads `scratch` into `buf`, reallocating when it grew or re-uploading
/// when the content or the owning surface changed.
fn upload_vertex_buffer<T: bytemuck::Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    id: u64,
    changed: bool,
    scratch: &[T],
    buf: &mut wgpu::Buffer,
    owner: &mut u64,
) {
    let byte_len = size_of_val(scratch);
    if buf.size() < byte_len as u64 {
        *buf = create_vertex_buffer::<T>(device, byte_len);
    }
    if changed || *owner != id {
        queue.write_buffer(buf, 0, bytemuck::cast_slice(scratch));
    }
    *owner = id;
}

#[cfg(test)]
mod tests;
