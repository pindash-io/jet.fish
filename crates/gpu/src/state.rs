// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window-level wgpu renderer state.

use std::sync::{Arc, Mutex};

use crate::pipeline::{
    GlyphVertex, GpuSetup, ImageVertex, PathVertex, SharedPipeline, create_vertex_buffer,
};

/// The glyph atlas shared by every window.
pub struct SharedAtlas {
    pub(crate) texture: Option<wgpu::Texture>,
    pub(crate) bg: Option<wgpu::BindGroup>,
    pub(crate) scratch: Vec<u8>,
    pub(crate) last_gen: u64,
}

impl SharedAtlas {
    /// Builds an empty shared atlas. The first `update_glyphs` creates the
    /// real texture array, uploading every page.
    #[must_use]
    pub const fn empty() -> Self {
        Self { texture: None, bg: None, scratch: Vec::new(), last_gen: u64::MAX }
    }
}

/// The GPU resources every window shares: the pipelines, with the sampler and
/// bind-group layouts, and the glyph atlas.
#[derive(Clone)]
pub struct SharedGpu {
    /// The pipelines, sampler and bind-group layouts.
    pub pipeline: Arc<SharedPipeline>,
    /// The shared glyph atlas.
    pub atlas: Arc<Mutex<SharedAtlas>>,
    /// The globals uniform.
    pub globals_buf: wgpu::Buffer,
}

/// The window-level renderer, holding the device, queue, the shared pipelines
/// and glyph atlas, the per-window image atlas, and the per-window vertex
/// buffers.
pub struct GpuState {
    /// The wgpu device.
    pub device: wgpu::Device,
    /// The wgpu command queue.
    pub queue: wgpu::Queue,

    /// The host window, for surface sizing.
    ///
    /// `None` in headless tests.
    pub window: Option<Arc<dyn winit::window::Window>>,

    /// The pipelines, sampler and bind-group layouts, shared by every window.
    pub(crate) pipeline: Arc<SharedPipeline>,
    /// The shared glyph atlas, texture array + bind group, uploaded once per
    /// generation by whichever window observes the bump first.
    pub(crate) atlas: Arc<Mutex<SharedAtlas>>,

    /// The dedicated RGBA8 texture for terminal images, Sixel / kitty / iTerm2.
    /// Per-window: each window's terminals own their own images.
    pub(crate) image_texture: wgpu::Texture,
    /// The bind group for the image pipeline, image texture + sampler.
    pub(crate) image_bg: wgpu::BindGroup,
    // Window-level globals uniform (mode, gamma, debug) + the group-0 layout
    // shared by every surface's view bind group.
    pub(crate) globals_buf: wgpu::Buffer,
    pub(crate) viewport_bgl: wgpu::BindGroupLayout,

    /// The path-shape vertices, `[under, over]`.
    pub(crate) path_vertex_buf: [wgpu::Buffer; 2],
    /// The atlas glyph vertices.
    pub(crate) glyph_vertex_buf: [wgpu::Buffer; 2],
    /// The surface id that last wrote each buffer slot.
    pub(crate) path_buf_owner: [u64; 2],
    pub(crate) glyph_buf_owner: [u64; 2],
    /// The image vertex buffer, separate pipeline: image shader, image texture.
    pub(crate) image_vertex_buf: wgpu::Buffer,
    /// The surface id that last wrote the image buffer.
    pub(crate) image_buf_owner: u64,
    /// The selection-highlight vertices.
    pub(crate) selection_vertex_buf: wgpu::Buffer,
}

impl GpuState {
    /// Returns the shared atlas's last uploaded generation, the `atlas_gen` a
    /// re-upload-avoiding caller should pass to `update_glyphs`.
    #[must_use]
    pub fn atlas_gen(&self) -> u64 {
        jetfish_globals::lock(&self.atlas).last_gen
    }

    /// Builds the window renderer's device and buffers.
    #[must_use]
    pub fn new(setup: GpuSetup<'_>, shared: SharedGpu, aw: u32, ah: u32) -> Self {
        let GpuSetup { device, queue, window } = setup;

        let image_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image atlas"),
            size: wgpu::Extent3d { width: aw, height: ah, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });

        let image_bg = {
            let image_view = image_texture.create_view(&wgpu::TextureViewDescriptor::default());
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("image bg"),
                layout: &shared.pipeline.image_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&image_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&shared.pipeline.sampler),
                    },
                ],
            })
        };

        let globals_buf = shared.globals_buf.clone();
        let viewport_bgl = shared.pipeline.viewport_bgl.clone();

        Self {
            device: device.clone(),
            queue: queue.clone(),
            window,
            pipeline: shared.pipeline,
            atlas: shared.atlas,
            image_texture,
            image_bg,
            globals_buf,
            viewport_bgl,
            path_vertex_buf: [
                create_vertex_buffer::<PathVertex>(device, 0),
                create_vertex_buffer::<PathVertex>(device, 0),
            ],
            glyph_vertex_buf: [
                create_vertex_buffer::<GlyphVertex>(device, 0),
                create_vertex_buffer::<GlyphVertex>(device, 0),
            ],
            path_buf_owner: [u64::MAX; 2],
            glyph_buf_owner: [u64::MAX; 2],
            image_vertex_buf: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("image vertices"),
                size: size_of::<ImageVertex>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            image_buf_owner: u64::MAX,
            selection_vertex_buf: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("selection vertices"),
                size: size_of::<PathVertex>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }
}
