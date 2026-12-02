// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The wgpu renderer, built on vertex-buffer instancing with one pipeline and
//! one merged RGBA8 atlas (grey mask in R, color overlays in RGBA).
//!
//! # Features
//!
//! The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:
//!
//! - `hotpath`: per-call hotpath instrumentation.

#![forbid(unsafe_code)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Vertex packing converts scene counts and glyph indices to the u32 the GPU layout requires; buffers are bounded well below 2^32"
)]
#![allow(
    missing_debug_implementations,
    reason = "wgpu surfaces do not implement Debug"
)]

use std::sync::Arc;

use glam::{Vec2, Vec4};
use vello_cpu::Pixmap;

use jetfish_engine::ImageQuad;
use jetfish_globals::Phase;
use jetfish_primitive::Primitive;

use jetfish_text::Raster;

pub mod config;
pub mod scroll;

pub use config::msaa_samples;
pub use scroll::{ScrollAnchor, Scrollbar, YShift, anchored_scroll, snapped_scroll_max};

use crate::scroll::{compute_y_shift, snapped_grid_h};

pub mod pipeline;

use pipeline::*;

pub mod frame;
pub use frame::{
    GlyphFrame, ImageCache, alt_grid_vscale, buf_hash, grid_vscale, post_tui_shift, upload_images,
};

/// The wgpu renderer state: device, queue, pipelines, and the vertex/atlas
/// buffers.
pub struct GpuState {
    /// The wgpu device.
    pub device: wgpu::Device,
    /// The wgpu command queue.
    pub queue: wgpu::Queue,

    /// The host window (for surface sizing); `None` in headless tests.
    pub window: Option<Arc<dyn winit::window::Window>>,
    /// The surface configuration (size, format, present mode).
    pub config: wgpu::SurfaceConfiguration,

    glyph_pipeline: wgpu::RenderPipeline,
    path_pipeline: wgpu::RenderPipeline,
    image_pipeline: wgpu::RenderPipeline,

    params: RenderParams,

    atlas_textures: Vec<wgpu::Texture>,
    atlas_bgs: Vec<wgpu::BindGroup>,
    atlas_sampler: wgpu::Sampler,
    /// Dedicated RGBA8 texture for terminal images (Sixel / kitty / iTerm2).
    /// Separate from the glyph atlas so images survive font-size switches.
    image_texture: wgpu::Texture,
    /// Bind group for the image pipeline: image texture + sampler.
    image_bg: wgpu::BindGroup,
    /// Last `atlas_generation` seen: skip re-upload when unchanged (scroll).
    pub last_atlas_gen: u64,
    // Bind groups & buffers (must stay alive)
    view_buf: wgpu::Buffer,
    viewport_bg: wgpu::BindGroup,
    /// Path-shape vertices (solid rects / lines / rounded), drawn by the
    /// path pipeline: `[under …, over …]` (see `path_ranges`).
    /// Doubled: index 0 = cursor-blink off, 1 = on: the blink flip swaps
    /// buffers instead of re-uploading (which kept the Metal heap alive).
    path_vertex_buf: [wgpu::Buffer; 2],
    /// Atlas glyph vertices (mask / color), drawn by the glyph pipeline.
    /// Doubled for the same blink-state reason as `path_vertex_buf`.
    glyph_vertex_buf: [wgpu::Buffer; 2],
    /// The blink state `update_glyphs` uploaded against; `render` draws this
    /// buffer so a blink flip mid-frame cannot read the stale sibling.
    blink_state: usize,
    /// Image vertex buffer (separate pipeline: image shader, image texture).
    image_vertex_buf: wgpu::Buffer,
    /// Number of image vertices in `image_vertex_buf`.
    image_vertex_count: u32,
    /// Selection-highlight vertices, drawn in their own buffer + draw call so
    /// a selection drag re-uploads only the small selection rects instead of
    /// the whole glyph buffer every mouse move.
    selection_vertex_buf: wgpu::Buffer,
    selection_vertex_count: u32,
    selection_vertex_scratch: Vec<PathVertex>,
    /// The selection tint, packed `0xRRGGBBAA`.
    selection_color: u32,
    /// Number of under-text image vertices (z < 0), drawn before the glyphs.
    under_image_vertex_count: u32,
    /// Cache of the last-uploaded image glyphs, keyed by the image hash.
    image_cache: Option<ImageCache>,

    /// Last-written vertex byte hashes. `update_glyphs` skips the
    /// `write_buffer` when a scratch buffer is unchanged (e.g. a cursor blink
    /// rebuilds only the path rects): the per-frame staging-buffer writes
    /// otherwise keep the Metal driver's private heap alive (~300 mb vs
    /// ~172 mb after purge).
    last_path_hash: [u64; 2],
    last_glyph_hash: [u64; 2],
    last_image_hash: u64,

    // Per-frame vertex-build scratch (see `VertexScratch`). `path_ranges`
    // = [under, over] into `path_vertex_buf`; `glyph_page_ranges` = per atlas
    // page into `glyph_vertex_buf`.
    vertex_scratch: VertexScratch,

    /// Last glyph y-shift (bottom-anchor/fractional scroll), reused by the
    /// selection-only update path so a drag doesn't recompute it.
    last_y_shift: f32,
    /// The padding offset used for the last selection build (physical px).
    last_pad: Vec2,
    /// Vertical grid stretch for the fixed ALT-screen grid (1.0 = none).
    last_vscale: f32,

    /// Last scroll offset written into the view, so a scale-factor change
    /// can rebuild them without losing the active scroll position.
    scroll_offset: f32,

    /// Per-frame scratch buffers, reused across frames so the visible-glyph
    /// cull and the vertex build don't reallocate every redraw.
    visible_scratch: Vec<Primitive>,
    image_vertex_scratch: Vec<ImageVertex>,

    /// Set when any GPU buffer/texture was rewritten since the last frame.
    ///
    /// `redraw()` skips the actual draw when no surface needs it, so idle
    /// frames (debounce polling, PTY bursts) stop re-rendering stale glyphs.
    pub needs_render: bool,

    /// Consecutive frames whose vertex scratch buffers stayed small (< half
    /// capacity). Once this crosses [`SHRINK_FRAMES`] the scratch `Vec`s are
    /// `shrink_to_fit`: a one-off resize/burst can grow them to ~80k glyphs
    /// (2.5 MiB each) and the capacity is otherwise kept forever.
    scratch_shrink_counter: u32,
}

impl GpuState {
    /// The surface size in physical px (the swapchain config's extent).
    pub const fn size(&self) -> Vec2 {
        Vec2::new(self.config.width as f32, self.config.height as f32)
    }

    /// Builds the renderer from a [`GpuSetup`], uploading the initial glyphs.
    pub fn create(
        setup: GpuSetup<'_>,
        shared: &SharedPipeline,
        aw: u32,
        ah: u32,
        scroll_offset: f32,
        params: RenderParams,
    ) -> Self {
        let GpuSetup {
            device,
            queue,
            window,
            config,
            atlas_pixmaps,
            glyphs,
        } = setup;
        // Logical size, kept fractional: truncating to u32 made the shader's
        // x/y → ndc mapping scale by `physical / floor(physical/dpi)` and
        // wobble the content left↔right by a pixel on every 1px resize.
        let screen_w = config.width as f32 / params.scale_factor;
        let screen_h = config.height as f32 / params.scale_factor;

        let mut scratch = VertexScratch {
            path_vertices: Vec::with_capacity(glyphs.len()),
            glyph_vertices: Vec::with_capacity(glyphs.len()),
            ..VertexScratch::default()
        };
        build_vertices(glyphs, atlas_pixmaps.len(), &mut scratch);
        let path_vertex_buf = [
            create_vertex_buffer(device, &scratch.path_vertices),
            create_vertex_buffer(device, &scratch.path_vertices),
        ];
        let glyph_vertex_buf = [
            create_vertex_buffer(device, &scratch.glyph_vertices),
            create_vertex_buffer(device, &scratch.glyph_vertices),
        ];

        let glyph_bgl = shared.glyph_bgl.clone();
        let viewport_bgl = shared.viewport_bgl.clone();

        let image_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image atlas"),
            size: wgpu::Extent3d {
                width: aw,
                height: ah,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut atlas_textures = Vec::new();
        let atlas_bgs = upload_atlas(
            device,
            queue,
            atlas_pixmaps,
            &[],
            &mut atlas_textures,
            &glyph_bgl,
            &shared.sampler,
        );

        let image_bg = {
            let image_view = image_texture.create_view(&wgpu::TextureViewDescriptor::default());
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("image bg"),
                layout: &shared.image_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&image_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&shared.sampler),
                    },
                ],
            })
        };

        let view = View::new(
            screen_w,
            screen_h,
            params.scale,
            scroll_offset,
            params.render_mode,
            params.bg,
            params.gamma,
        );
        let view_buf = create_view_buf(device, &view);
        let viewport_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewport bg"),
            layout: &viewport_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: view_buf.as_entire_binding(),
            }],
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            window,
            config,
            glyph_pipeline: shared.glyph_pipeline.clone(),
            path_pipeline: shared.path_pipeline.clone(),
            image_pipeline: shared.image_pipeline.clone(),
            params,
            atlas_textures,
            atlas_bgs,
            atlas_sampler: shared.sampler.clone(),
            image_texture,
            image_bg,
            last_atlas_gen: u64::MAX,
            view_buf,
            viewport_bg,
            path_vertex_buf,
            glyph_vertex_buf,
            blink_state: 0,
            image_vertex_buf: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("image vertices"),
                size: size_of::<ImageVertex>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            selection_vertex_buf: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("selection vertices"),
                size: size_of::<PathVertex>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            selection_vertex_count: 0,
            selection_vertex_scratch: Vec::new(),
            selection_color: 0,
            image_vertex_count: 0,
            under_image_vertex_count: 0,
            image_cache: None,
            last_path_hash: [u64::MAX; 2],
            last_glyph_hash: [u64::MAX; 2],
            last_image_hash: u64::MAX,
            vertex_scratch: scratch,
            last_y_shift: 0.0,
            last_pad: Vec2::ZERO,
            last_vscale: 1.0,
            scroll_offset: 0.0,
            visible_scratch: Vec::new(),
            image_vertex_scratch: Vec::new(),
            needs_render: true,
            scratch_shrink_counter: 0,
        }
    }

    fn make_view(&self, scroll_offset: f32) -> View {
        // Top-down (line_term) bakes the scroll into the layout; bottom-up
        // grid backends use the shader offset.
        let scroll_offset = if self.params.bottom_up {
            scroll_offset
        } else {
            0.0
        };
        let lw = self.config.width as f32 / self.params.scale_factor;
        let lh = self.config.height as f32 / self.params.scale_factor;
        View::new(
            lw,
            lh,
            self.params.scale,
            scroll_offset,
            self.params.render_mode,
            self.params.bg,
            self.params.gamma,
        )
    }

    /// Updates the scroll offset and re-writes the view uniform.
    pub fn update_scroll(&mut self, scroll_offset: f32) {
        self.scroll_offset = scroll_offset;
        let u = self.make_view(scroll_offset);
        self.queue
            .write_buffer(&self.view_buf, 0, bytemuck::bytes_of(&u));
        self.needs_render = true;
    }

    /// Update the default background color (OSC 11 changed the viewport
    /// background): refresh the clear color + the shader view so the empty
    /// margin below the grid matches the cells.
    pub fn set_bg(&mut self, bg: [f32; 4]) {
        if self.params.bg == bg {
            return;
        }
        self.params.bg = bg;
        let u = self.make_view(self.scroll_offset);
        self.queue
            .write_buffer(&self.view_buf, 0, bytemuck::bytes_of(&u));
        self.needs_render = true;
    }

    /// Rebuild the view at the new physical-to-logical pixel scale.
    /// The glyph/atlas geometry is rebuilt on the next relayout; this only
    /// fixes the ndc mapping + scroll offset so the current frame isn't
    /// stretched.
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        if (self.params.scale_factor - scale_factor).abs() < f32::EPSILON {
            return;
        }
        self.params.scale_factor = scale_factor;
        self.params.scale = scale_factor.recip();
        // Don't rewrite the view here: the `Resized` event that follows the
        // scale change runs `handle_resize` → `update_scroll`, which writes
        // the view with the correct (new) physical size + scale. Writing it
        // now would use the stale physical size and produce a stretched frame.
        self.needs_render = true;
    }

    /// Uploads the glyph, image, selection, and UI vertices for the frame.
    #[fastrace::trace]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn update_glyphs(
        &mut self,
        glyphs: &[Primitive],
        atlas_pixmaps: &[Arc<Pixmap>],
        images: &[ImageQuad],
        frame: GlyphFrame,
        selection: Vec<Primitive>,
        ui: Vec<Primitive>,
    ) {
        let GlyphFrame {
            scroll_y,
            atlas_gen,
            cell_h,
            viewport_cropped,
            is_alt,
            anchor,
            content_overflows,
            post_tui,
            padding,
            inner,
        } = frame;
        // Any update_glyphs call rewrites the vertex buffers (or the
        // atlas textures), so the next frame must draw them.
        self.needs_render = true;

        let page_max = glyphs.iter().map(Primitive::page).max().unwrap_or(0);

        // Auto-scroll: when text overflows viewport, shift so bottom is visible.
        // bottom_up mode always hugs the viewport bottom.
        // Fractional (sub-cell) scroll for top-down: the layout window moves
        // in whole cells, so the remainder must shift the glyphs smoothly.
        let y_shift: f32 = if glyphs.is_empty() {
            0.0
        } else if post_tui {
            post_tui_shift(inner.y, cell_h, content_overflows)
        } else {
            compute_y_shift(YShift {
                text_bottom: glyph_max_bottom(glyphs),
                viewport_h: inner.y,
                cell_h,
                scroll_y,
                viewport_cropped,
                anchor,
                bottom_up: self.params.bottom_up,
                content_overflows,
            })
        };
        self.last_y_shift = y_shift;
        log::info!(target:
            "yshift",
            "y_shift={y_shift} scroll_y={scroll_y} cell_h={cell_h} inner_y={} grid_h={} post_tui={post_tui} overflow={content_overflows} anchor={:?} bottom_up={}",
            inner.y,
            snapped_grid_h(inner.y, cell_h),
            anchor,
            self.params.bottom_up,
        );
        // The glyph positions are physical px; the padding is logical:
        // scale it before offsetting.
        let pad = padding * self.params.scale_factor;
        self.last_pad = pad;

        // The ALT screen is a fixed grid: stretch it vertically to fill the
        // inner area exactly, so a TUI's view matches `inner` (no sub-cell
        // margin above the bottom padding). The MAIN screen uses fractional
        // scroll for the margin, so it must stay unstretched.
        let vscale = grid_vscale(
            is_alt,
            inner.y,
            cell_h,
            matches!(anchor, ScrollAnchor::Top),
            scroll_y >= cell_h,
        );
        self.last_vscale = vscale;

        // Selection tint draws in its own buffer + draw call, between the
        // page-0 solid rects (cell backgrounds and cursor) and the text
        // glyphs, so a selection drag re-uploads only the small selection
        // rects instead of the whole glyph buffer every mouse move.
        self.build_selection(&selection, y_shift, pad, vscale);

        // Glyphs arrive in grid coords; offset into surface coords and clip
        // to the padded grid so the partial bottom row (rendered by the cell
        // layout for the sub-cell margin) does not spill into the bottom
        // padding.
        let inner_top = pad.y;
        let inner_bottom = pad.y + inner.y;
        let visible = &mut self.visible_scratch;
        visible.clear();
        for g in glyphs {
            let (mut pos, mut size) = (g.pos(), g.size());
            // Atlas rows clip only for glyphs; shapes and images have no atlas.
            let mut atlas = g.glyph().map(|gl| (gl.atlas_pos, gl.atlas_size));
            if vscale != 1.0 {
                pos.y *= vscale;
                size.y *= vscale;
            }
            pos.x += pad.x;
            pos.y += y_shift + pad.y;
            let top = pos.y;
            let bottom = top + size.y;
            if bottom <= inner_top || top >= inner_bottom {
                continue;
            }
            // Bottom clip (the partial last row).
            if bottom > inner_bottom {
                let cut = bottom - inner_bottom;
                let frac = (size.y - cut) / size.y;
                size.y -= cut;
                if let Some((_, atlas_size)) = &mut atlas
                    && atlas_size.y > 0
                {
                    atlas_size.y = (atlas_size.y as f32 * frac).round().max(1.0) as u16;
                }
            }
            // Top clip (defensive).
            if top < inner_top {
                let cut = inner_top - top;
                let frac = (size.y - cut) / size.y;
                size.y -= cut;
                if let Some((atlas_pos, atlas_size)) = &mut atlas
                    && atlas_size.y > 0
                {
                    let removed = (atlas_size.y as f32 * (1.0 - frac)).round() as u16;
                    atlas_pos.y += removed;
                    atlas_size.y = (atlas_size.y as f32 * frac).round().max(1.0) as u16;
                }
                pos.y = inner_top;
            }
            let mut g = *g;
            g.set_pos(pos);
            g.set_size(size);
            if let (Some((atlas_pos, atlas_size)), Some(gl)) = (atlas, g.glyph_mut()) {
                gl.atlas_pos = atlas_pos;
                gl.atlas_size = atlas_size;
            }
            visible.push(g);
        }

        // `collect_glyph_runs` gathers runs in rayon order, so text glyphs are
        // not contiguous by atlas page. `build_vertices` groups them by page
        // transitions, so a stable sort here keeps the page-0 background blocks
        // in front of the text and the page ranges contiguous.
        visible.sort_by_key(Primitive::page);

        // The surface is transparent (clear alpha 0): the window's background
        // color shows through the default-bg cells. No full-surface bg solid.

        // The UI overlay (scrollbar, split dividers) is in viewport coordinates,
        // added after the y-shift and never culled. A synthetic last page draws it
        // over the text and cell backgrounds; it never samples the atlas, so that
        // page reuses the last bind group.
        if !ui.is_empty() {
            let ui_page = page_max.saturating_add(1);
            let mut ui = ui;
            for g in &mut ui {
                g.set_page(ui_page);
            }
            visible.extend(ui);
        }

        // Upload terminal images (Sixel / kitty / iTerm2) to the dedicated
        // image texture and build their vertices into the separate image
        // buffer (drawn by the image pipeline after the glyph pass).
        let mut image_quads = if images.is_empty() {
            self.image_cache = None;
            self.under_image_vertex_count = 0;
            Vec::new()
        } else {
            let hash = ImageQuad::hash_all(images);
            // Under-text images (z < 0) are drawn before the glyph pass; sort
            // them first so the vertex buffer is [under …, over …].
            self.under_image_vertex_count = images.iter().filter(|i| i.z_index < 0).count() as u32;
            match &self.image_cache {
                Some(cache) if cache.hash == hash => cache.quads.clone(),
                _ => {
                    let mut ordered: Vec<ImageQuad> = images.to_vec();
                    ordered.sort_by_key(|i| i.z_index >= 0);
                    let quads = upload_images(&self.queue, &self.image_texture, &ordered);
                    self.image_cache = Some(ImageCache {
                        hash,
                        quads: quads.clone(),
                    });
                    quads
                }
            }
        };
        // Images arrive in grid coords like the glyphs; offset into surface
        // coords (padding + sub-cell scroll remainder) so they align with
        // the padded text.
        for g in &mut image_quads {
            if vscale != 1.0 {
                g.pos.y *= vscale;
                g.size.y *= vscale;
            }
            g.pos.x += pad.x;
            g.pos.y += y_shift + pad.y;
        }
        build_image_vertices(&image_quads, &mut self.image_vertex_scratch);
        let image_vertex_bytes = bytemuck::cast_slice(&self.image_vertex_scratch);
        let image_hash = buf_hash(image_vertex_bytes);
        if self.image_vertex_buf.size() < image_vertex_bytes.len() as u64 {
            self.image_vertex_buf = create_vertex_buffer(&self.device, &self.image_vertex_scratch);
            self.last_image_hash = image_hash;
        } else if image_hash != self.last_image_hash {
            self.queue
                .write_buffer(&self.image_vertex_buf, 0, image_vertex_bytes);
            self.last_image_hash = image_hash;
        }
        self.image_vertex_count = self.image_vertex_scratch.len() as u32;

        if visible.is_empty() && self.image_vertex_count == 0 {
            // No glyphs and no images: clear the ranges so the render loop
            // draws nothing. Without this, a terminal `clear` left the
            // previous frame's ranges (and stale vertex buffers) alive, and
            // `has_glyphs` stayed true → the old glyphs were redrawn as an
            // afterimage.
            self.vertex_scratch.path_ranges.clear();
            self.vertex_scratch.glyph_page_ranges.clear();
            return;
        }

        // Re-upload atlas textures only when new glyphs were rasterized
        // Scrolling within the same layout window reuses the same glyphs and
        // pixmaps, so the upload is skipped.
        if atlas_gen != self.last_atlas_gen {
            let glyph_bgl = self.glyph_pipeline.get_bind_group_layout(1);
            let atlas_bgs = upload_atlas(
                &self.device,
                &self.queue,
                atlas_pixmaps,
                &Raster::shared().take_dirty_pages().unwrap_or_default(),
                &mut self.atlas_textures,
                &glyph_bgl,
                &self.atlas_sampler,
            );
            self.atlas_bgs = atlas_bgs;
            self.last_atlas_gen = atlas_gen;
        }

        if visible.len() > 100_000 || self.atlas_textures.len() > 8 {
            log::info!(target:
                "mem",
                "gpu visible={} atlas_tex={} path_cap={} glyph_cap={}",
                visible.len(),
                self.atlas_textures.len(),
                self.vertex_scratch.path_vertices.capacity(),
                self.vertex_scratch.glyph_vertices.capacity(),
            );
        }
        // Build vertices (shared logic, split path vs glyph)
        build_vertices(visible, self.atlas_textures.len(), &mut self.vertex_scratch);
        // Upload path-shape vertices into the current blink-state buffer.
        // The phase is stable here: `about_to_wait` flips it, then one redraw
        // `render` draws the same buffer this upload just wrote (via
        // `self.blink_state`), so a blink flip mid-frame cannot read the
        // stale sibling buffer.
        let state = Phase::cursor_blink_on() as usize;
        self.blink_state = state;
        let path_bytes = bytemuck::cast_slice(&self.vertex_scratch.path_vertices);
        let path_hash = buf_hash(path_bytes);
        if self.path_vertex_buf[state].size() < path_bytes.len() as u64 {
            self.path_vertex_buf[state] =
                create_vertex_buffer(&self.device, &self.vertex_scratch.path_vertices);
            self.last_path_hash[state] = path_hash;
        } else if path_hash != self.last_path_hash[state] {
            self.queue
                .write_buffer(&self.path_vertex_buf[state], 0, path_bytes);
            self.last_path_hash[state] = path_hash;
        }
        // Upload atlas-glyph vertices into the current blink-state buffer.
        let glyph_bytes = bytemuck::cast_slice(&self.vertex_scratch.glyph_vertices);
        let glyph_hash = buf_hash(glyph_bytes);
        if self.glyph_vertex_buf[state].size() < glyph_bytes.len() as u64 {
            self.glyph_vertex_buf[state] =
                create_vertex_buffer(&self.device, &self.vertex_scratch.glyph_vertices);
            self.last_glyph_hash[state] = glyph_hash;
        } else if glyph_hash != self.last_glyph_hash[state] {
            self.queue
                .write_buffer(&self.glyph_vertex_buf[state], 0, glyph_bytes);
            self.last_glyph_hash[state] = glyph_hash;
        }

        self.shrink_scratch_buffers();
    }

    /// Hysteresis-reclaim the vertex scratch buffers after a burst.
    ///
    /// Shrink back to the current size once the used length stays under half
    /// capacity for [`SHRINK_FRAMES`] consecutive frames.
    fn shrink_scratch_buffers(&mut self) {
        const SHRINK_FRAMES: u32 = 16;
        let path = self.vertex_scratch.path_vertices.len();
        let glyph = self.vertex_scratch.glyph_vertices.len();
        let image = self.image_vertex_scratch.len();
        let visible = self.visible_scratch.len();
        let small = (path * 4 < self.vertex_scratch.path_vertices.capacity())
            && (glyph * 4 < self.vertex_scratch.glyph_vertices.capacity())
            && (image * 4 < self.image_vertex_scratch.capacity())
            && (visible * 4 < self.visible_scratch.capacity());
        if !small {
            self.scratch_shrink_counter = 0;
            return;
        }
        self.scratch_shrink_counter += 1;
        if self.scratch_shrink_counter < SHRINK_FRAMES {
            return;
        }
        self.scratch_shrink_counter = 0;
        self.vertex_scratch.path_vertices.shrink_to_fit();
        self.vertex_scratch.glyph_vertices.shrink_to_fit();
        self.image_vertex_scratch.shrink_to_fit();
        self.visible_scratch.shrink_to_fit();
    }

    /// Rebuild only the selection-highlight buffer (for a selection drag),
    /// reusing the last glyph `y_shift`: the glyph vertex buffer is left
    /// untouched.
    pub fn update_selection_only(&mut self, selection: &[Primitive]) {
        self.build_selection(
            selection,
            self.last_y_shift,
            self.last_pad,
            self.last_vscale,
        );
        self.needs_render = true;
    }

    /// Build + upload the selection-highlight vertices into their own buffer.
    /// Re-uploading a few dozen rects is far cheaper than rewriting the whole
    /// glyph vertex buffer on every mouse-move during a selection drag.
    fn build_selection(&mut self, selection: &[Primitive], y_shift: f32, pad: Vec2, vscale: f32) {
        self.selection_vertex_scratch.clear();
        self.selection_vertex_count = 0;
        if selection.is_empty() {
            return;
        }
        // The selection color rides in its vertices, so only the rects move.
        self.selection_color = selection[0]
            .path()
            .map_or(self.selection_color, |p| p.color);
        for g in selection {
            let (mut pos, mut size) = (g.pos(), g.size());
            if vscale != 1.0 {
                pos.y *= vscale;
                size.y *= vscale;
            }
            pos.y += y_shift + pad.y;
            pos.x += pad.x;
            let kind = g.path().map_or(0, |p| p.shape.kind());
            self.selection_vertex_scratch.push(PathVertex {
                pos,
                size,
                color: self.selection_color.swap_bytes(),
                kind,
            });
        }
        let bytes = bytemuck::cast_slice(&self.selection_vertex_scratch);
        if self.selection_vertex_buf.size() < bytes.len() as u64 {
            self.selection_vertex_buf =
                create_vertex_buffer(&self.device, &self.selection_vertex_scratch);
        } else {
            self.queue
                .write_buffer(&self.selection_vertex_buf, 0, bytes);
        }
        self.selection_vertex_count = self.selection_vertex_scratch.len() as u32;
    }

    /// Bind the image pipeline and draw a vertex range of `image_vertex_buf`.
    fn draw_images(&self, p: &mut wgpu::RenderPass<'_>, range: std::ops::Range<u32>) {
        p.set_pipeline(&self.image_pipeline);
        p.set_bind_group(1, &self.image_bg, &[]);
        p.set_vertex_buffer(0, self.image_vertex_buf.slice(..));
        p.draw(0..4, range);
    }

    /// Bind the path pipeline and draw one `path_vertex_buf` range (the
    /// under-text and over-text overlay share this).
    fn draw_path_range(&self, p: &mut wgpu::RenderPass<'_>, range: Option<&(u32, u32)>) {
        if let Some(&(start, count)) = range
            && count > 0
        {
            p.set_pipeline(&self.path_pipeline);
            let state = self.blink_state;
            p.set_vertex_buffer(0, self.path_vertex_buf[state].slice(..));
            p.draw(0..4, start..start + count);
        }
    }

    /// Render glyphs directly to the swapchain via MSAA resolve.
    /// On Apple Silicon tbdr, this stays in tile memory: faster than
    /// `resolve→cached_output→copy_to_swapchain`.
    #[fastrace::trace]
    pub fn render(
        &mut self,
        swapchain_tex: &wgpu::Texture,
        msaa_tex: Option<&wgpu::Texture>,
        rect: Vec4,
        clear: bool,
    ) {
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        // Clamp the scissor rect to the actual swapchain texture. During a
        // live resize the swapchain can be reconfigured to the new size
        // before winit's `inner_size()` (the `rect` source) catches up, so
        // `rect` can exceed the just-reconfigured texture and panic
        // `set_scissor_rect` ("not contained in the render target").
        let tex_w = swapchain_tex.width() as f32;
        let tex_h = swapchain_tex.height() as f32;
        let x = rect.x.clamp(0.0, tex_w);
        let y = rect.y.clamp(0.0, tex_h);
        let rect = Vec4::new(
            x,
            y,
            rect.z.clamp(0.0, tex_w - x),
            rect.w.clamp(0.0, tex_h - y),
        );

        let has_glyphs = self
            .vertex_scratch
            .glyph_page_ranges
            .iter()
            .any(|&(_, c)| c > 0);
        let has_images = self.image_vertex_count > 0;
        log::trace!(target:
            "atlas",
            "render has_glyphs={has_glyphs} pages={:?} atlas_bgs={} tex={}",
            self.vertex_scratch.glyph_page_ranges,
            self.atlas_bgs.len(),
            self.atlas_textures.len(),
        );
        log::info!(target:
            "render",
            "rect={}x{}+{}x{} tex={}x{} cfg={}x{} scale={} clear={} bg=({:.3},{:.3},{:.3},{:.3})",
            rect.x,
            rect.y,
            rect.z,
            rect.w,
            swapchain_tex.width(),
            swapchain_tex.height(),
            self.config.width,
            self.config.height,
            self.params.scale_factor,
            clear,
            self.params.bg[0],
            self.params.bg[1],
            self.params.bg[2],
            self.params.bg[3],
        );
        let swap_view = swapchain_tex.create_view(&wgpu::TextureViewDescriptor::default());
        // Single-sample (no MSAA): render straight to the swapchain: a
        // single-sample texture can't be a resolve source, and there is no
        // full-window MSAA target to allocate.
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
                                r: self.params.bg[0] as f64,
                                g: self.params.bg[1] as f64,
                                b: self.params.bg[2] as f64,
                                // Opaque: the terminal background is solid. Alpha
                                // 0 here made the empty area transparent and the
                                // desktop showed through the window.
                                a: self.params.bg[3] as f64,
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
            // Group 0 is the view uniform, shared by every pipeline and
            // constant across the pass: set it once.
            p.set_bind_group(0, &self.viewport_bg, &[]);
            // Under-text image pass (z < 0), before the glyphs
            if has_images && self.under_image_vertex_count > 0 {
                self.draw_images(&mut p, 0..self.under_image_vertex_count);
            }
            // Path-under: solid rects (bg, cell backgrounds, cursor)
            self.draw_path_range(&mut p, self.vertex_scratch.path_ranges.first());

            // Selection tint (path rects in their own buffer)
            if self.selection_vertex_count > 0 {
                p.set_pipeline(&self.path_pipeline);
                p.set_vertex_buffer(0, self.selection_vertex_buf.slice(..));
                p.draw(0..4, 0..self.selection_vertex_count);
            }

            // Glyph (text) pages, one draw per atlas page
            if has_glyphs {
                p.set_pipeline(&self.glyph_pipeline);
                let state = self.blink_state;
                p.set_vertex_buffer(0, self.glyph_vertex_buf[state].slice(..));
                for (page, (start, count)) in self
                    .vertex_scratch
                    .glyph_page_ranges
                    .iter()
                    .copied()
                    .enumerate()
                {
                    if count == 0 {
                        continue;
                    }
                    let Some(bg) = self.atlas_bgs.get(page) else {
                        log::error!(
                            "gpu_draw: page {} out of bounds (atlas_bgs len={})",
                            page,
                            self.atlas_bgs.len()
                        );
                        continue;
                    };
                    p.set_bind_group(1, bg, &[]);
                    p.draw(0..4, start..start + count);
                }
            }

            // Path-over: UI overlay (scrollbar / split dividers)
            self.draw_path_range(&mut p, self.vertex_scratch.path_ranges.get(1));
            // Over-text image pass (z >= 0), after the glyphs
            if has_images && self.under_image_vertex_count < self.image_vertex_count {
                self.draw_images(
                    &mut p,
                    self.under_image_vertex_count..self.image_vertex_count,
                );
            }
        }

        self.queue.submit(std::iter::once(enc.finish()));
    }
}
