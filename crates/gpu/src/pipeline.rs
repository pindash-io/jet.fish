// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! GPU pipeline resources, vertex building, and atlas upload. The shared
//! data types live here because `GpuState`, `TerminalSurface`, and the window
//! layer all use them.

use std::mem::offset_of;
use std::sync::Arc;

use glam::Vec2;
use vello_cpu::Pixmap;
use wgpu::util::DeviceExt;

use jetfish_primitive::{ImagePrimitive, Primitive};

// wesl-compiled shader sources (see build.rs)
const GLYPH_SHADER: &str = include_str!(concat!(env!("OUT_DIR"), "/glyph.wgsl"));
const PATH_SHADER: &str = include_str!(concat!(env!("OUT_DIR"), "/path.wgsl"));
const IMAGE_SHADER: &str = include_str!(concat!(env!("OUT_DIR"), "/image.wgsl"));

// One vertex struct per pipeline, mirroring its WGSL input: the shader reads
// only what it draws. `vertex_buffer_layout()` derives offsets via
// `offset_of!`, so the field order here is the source of truth.

/// Atlas glyph: uv origin + kind, atlas size, and the ink and per-glyph
/// background colors.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlyphVertex {
    /// Glyph origin (logical px).
    pub pos: Vec2,
    /// Width and height.
    pub size: Vec2,
    /// Ink color, `pack_color`.
    pub fg: u32,
    /// Per-glyph background, `pack_color`.
    pub bg: u32,
    /// Atlas UV origin and kind, packed.
    pub uv_packed: u32,
    /// Atlas size, packed.
    pub atlas_size_packed: u32,
}

/// Shape: position, size, color, and the shape's kind. No atlas and no
/// background: a shape has neither.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PathVertex {
    /// Origin (logical px).
    pub pos: Vec2,
    /// Width and height.
    pub size: Vec2,
    /// Color, byte-swapped for `unpack4x8unorm`.
    pub color: u32,
    /// Shape kind: 0 rect, 1 rounded, 2 curly.
    pub kind: u32,
}

/// Image: position, size, and the texture rectangle to sample.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ImageVertex {
    /// Origin (logical px).
    pub pos: Vec2,
    /// Width and height.
    pub size: Vec2,
    /// Texture UV origin, packed.
    pub uv_packed: u32,
    /// Texture UV size, packed.
    pub uv_size_packed: u32,
}

/// Pack a texture origin and, for glyphs, the kind.
///
/// 14 bits per coordinate: an origin past 16383 would spill into the next
/// field, so the glyph atlas and the image atlas are both bounded well below
/// that (`text::config::ATLAS_SIZE` asserts it).
#[inline]
pub const fn pack_uv(x: u32, y: u32, kind: u32) -> u32 {
    x | (y << 14) | (kind << 29)
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
/// The view uniform, mirrored by the WGSL shader.
pub struct View {
    /// The screen size (logical px).
    pub screen_size: Vec2,
    /// The scale factor (physical / logical).
    pub scale: f32,
    /// The scroll offset.
    pub scroll_offset: f32,
    /// The render mode (0 masked, 1 color, 2 bitmap).
    pub render_mode: u32,
    /// Padding to 16-byte align `bg`.
    pub _pad: [f32; 3],
    /// The background color.
    pub bg: [f32; 4],
    /// The gamma-corrected blend factors.
    pub gamma: [f32; 4],
}

impl View {
    /// A view uniform for the given screen size, scale, scroll, and colors.
    pub fn new(
        screen_w: f32,
        screen_h: f32,
        scale: f32,
        scroll_offset: f32,
        render_mode: u32,
        bg: [f32; 4],
        gamma: [f32; 4],
    ) -> Self {
        Self {
            screen_size: Vec2::new(screen_w, screen_h),
            scale,
            scroll_offset,
            render_mode,
            _pad: [0.0; 3],
            bg,
            gamma,
        }
    }
}

/// Render parameters (immutable after creation).
pub struct RenderParams {
    /// Glyph scale (cell height / base font size).
    pub scale: f32,
    /// Physical-to-logical pixel scale.
    pub scale_factor: f32,
    /// The render mode (0 masked, 1 color, 2 bitmap).
    pub render_mode: u32,
    /// The background color.
    pub bg: [f32; 4],
    /// The gamma-corrected blend factors.
    pub gamma: [f32; 4],
    /// Whether the terminal scrolls bottom-up.
    pub bottom_up: bool,
}

/// Bundle of resources passed to `GpuState::create`.
pub struct GpuSetup<'a> {
    /// The wgpu device.
    pub device: &'a wgpu::Device,
    /// The wgpu command queue.
    pub queue: &'a wgpu::Queue,
    /// The host window; `None` in headless tests.
    pub window: Option<Arc<dyn winit::window::Window>>,
    /// The surface configuration.
    pub config: wgpu::SurfaceConfiguration,
    /// The initial atlas pixmaps.
    pub atlas_pixmaps: &'a [Arc<Pixmap>],
    /// The initial glyphs.
    pub glyphs: &'a [Primitive],
}

/// Pipelines + sampler shared by every surface: glyphs, path shapes, images.
pub struct SharedPipeline {
    /// The glyph (mask / color atlas) pipeline.
    pub glyph_pipeline: wgpu::RenderPipeline,
    /// The path-shape pipeline.
    pub path_pipeline: wgpu::RenderPipeline,
    /// The image pipeline.
    pub image_pipeline: wgpu::RenderPipeline,
    /// The shared atlas sampler.
    pub sampler: wgpu::Sampler,
    /// The glyph pipeline's bind-group layout.
    pub glyph_bgl: wgpu::BindGroupLayout,
    /// The image pipeline's bind-group layout.
    pub image_bgl: wgpu::BindGroupLayout,
    /// Group 0: the view uniform at binding 0.
    pub viewport_bgl: wgpu::BindGroupLayout,
}

impl SharedPipeline {
    /// Builds the shared pipelines, sampler, and bind-group layouts.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let glyph_bgl = create_glyph_bgl(device);
        let image_bgl = create_image_bgl(device);
        let viewport_bgl = create_viewport_bgl(device);
        let glyph_pipeline = create_glyph_pipeline(device, format, &glyph_bgl, &viewport_bgl);
        let path_pipeline = create_path_pipeline(device, format, &viewport_bgl);
        let image_pipeline = create_image_pipeline(device, format, &image_bgl, &viewport_bgl);
        let sampler = create_atlas_sampler(device);
        Self {
            glyph_pipeline,
            path_pipeline,
            image_pipeline,
            sampler,
            glyph_bgl,
            image_bgl,
            viewport_bgl,
        }
    }
}

/// Shared GPU instance/adapter/device/queue.
///
/// Created once and reused by every window so multiple terminals don't each
/// spin up a device.
pub struct GpuContext {
    /// The wgpu instance.
    pub instance: wgpu::Instance,
    /// The chosen adapter.
    pub adapter: wgpu::Adapter,
    /// The shared device.
    pub device: wgpu::Device,
    /// The shared command queue.
    pub queue: wgpu::Queue,
}

impl GpuContext {
    /// Creates the instance, picks a high-performance adapter, and requests
    /// the shared device.
    pub fn new(
        display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
    ) -> Result<Self, jetfish_protocol::Error> {
        use snafu::ResultExt as _;
        // Linux: Vulkan with gl fallback (primary is Vulkan-only there).
        let backends = cfg_select! {
            target_os = "linux" => wgpu::Backends::VULKAN | wgpu::Backends::GL,
            _ => wgpu::Backends::PRIMARY,
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: wgpu::BackendOptions::default(),
            display,
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .whatever_context::<_, jetfish_protocol::Error>("no compatible GPU adapter")?;
        {
            let info = adapter.get_info();
            log::info!(target:
                "gpu",
                "adapter={} backend={:?} driver={}",
                info.name,
                info.backend,
                info.driver
            );
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("jetfish-shared-device"),
            required_features: wgpu::Features::default(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            experimental_features: wgpu::ExperimentalFeatures::default(),
            trace: wgpu::Trace::Off,
        }))
        .whatever_context::<_, jetfish_protocol::Error>("failed to create GPU device")?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }
}

/// Per-frame vertex-build scratch.
///
/// The two vertex buffers and the per-draw index ranges. Reused across
/// frames.
#[derive(Default)]
pub struct VertexScratch {
    /// Path-shape vertices (under / over the glyphs).
    pub path_vertices: Vec<PathVertex>,
    /// Atlas glyph vertices.
    pub glyph_vertices: Vec<GlyphVertex>,
    /// Path draw ranges `(start, count)` per draw call.
    pub path_ranges: Vec<(u32, u32)>,
    /// Glyph draw ranges `(start, count)` per atlas page.
    pub glyph_page_ranges: Vec<(u32, u32)>,
}

/// Max of `g.pos.y + g.size.y` across glyphs (simd max reduction).
pub fn glyph_max_bottom(glyphs: &[Primitive]) -> f32 {
    use fearless_simd::{Level, Simd, dispatch, prelude::*};

    #[inline(always)]
    pub(crate) fn inner<S: Simd>(simd: S, glyphs: &[Primitive]) -> f32 {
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

/// Builds the image-pipeline vertex buffer; images sample their own texture.
pub fn build_image_vertices(images: &[ImagePrimitive], vertices: &mut Vec<ImageVertex>) {
    vertices.clear();
    for img in images {
        vertices.push(ImageVertex {
            pos: img.pos,
            size: img.size,
            uv_packed: pack_uv(u32::from(img.uv_pos.x), u32::from(img.uv_pos.y), 0),
            uv_size_packed: u32::from(img.uv_size.x) | (u32::from(img.uv_size.y) << 16),
        });
    }
}

/// Builds the two vertex buffers.
///
/// Path shapes and atlas glyphs. Path shapes draw in z-order; glyphs group by
/// atlas page.
#[fastrace::trace]
pub fn build_vertices(primitives: &[Primitive], num_pages: usize, scratch: &mut VertexScratch) {
    let VertexScratch {
        path_vertices,
        glyph_vertices,
        path_ranges,
        glyph_page_ranges,
    } = scratch;
    path_vertices.clear();
    glyph_vertices.clear();
    path_ranges.clear();
    glyph_page_ranges.clear();

    // The input is sorted by `page_index` (page 0 solids, then text pages, the
    // synthetic UI page last), so one pass partitions it into path shapes and
    // atlas glyphs, preserving z-order without a second sort. Page-0 shapes draw
    // under the text; higher pages are the UI overlay.
    let mut path_under = 0_u32;
    let mut path_over = 0_u32;
    let mut cur_page = 0_u32;
    let mut page_start = 0_u32;

    for prim in primitives {
        match prim {
            Primitive::Glyph(g) => {
                if g.page_index != cur_page {
                    if page_start < glyph_vertices.len() as u32 {
                        glyph_page_ranges
                            .push((page_start, glyph_vertices.len() as u32 - page_start));
                    }
                    cur_page = g.page_index;
                    page_start = glyph_vertices.len() as u32;
                }
                glyph_vertices.push(GlyphVertex {
                    pos: g.pos,
                    size: g.size,
                    fg: g.color.swap_bytes(),
                    bg: g.bg_color.swap_bytes(),
                    uv_packed: pack_uv(
                        u32::from(g.atlas_pos.x),
                        u32::from(g.atlas_pos.y),
                        g.kind.kind(),
                    ),
                    atlas_size_packed: u32::from(g.atlas_size.x)
                        | (u32::from(g.atlas_size.y) << 16),
                });
            }
            Primitive::Path(p) => {
                path_vertices.push(PathVertex {
                    pos: p.pos,
                    size: p.size,
                    color: p.color.swap_bytes(),
                    kind: p.shape.kind(),
                });
                if p.page_index == 0 {
                    path_under += 1;
                } else {
                    path_over += 1;
                }
            }
            // Images have their own buffer and pipeline.
            Primitive::Image(_) => {}
        }
    }

    let glyph_count = glyph_vertices.len() as u32;
    if page_start < glyph_count {
        glyph_page_ranges.push((page_start, glyph_count - page_start));
    }
    while glyph_page_ranges.len() < num_pages {
        glyph_page_ranges.push((glyph_count, 0));
    }

    // path_ranges = [under, over] into `path_vertices`. Under comes first
    // because page 0 precedes the synthetic UI page in the input order.
    if path_under > 0 {
        path_ranges.push((0, path_under));
    }
    if path_over > 0 {
        path_ranges.push((path_under, path_over));
    }
}

/// Creates a vertex buffer, padding a zero vertex so an empty frame stays
/// valid (wgpu rejects 0-size vertex buffers).
pub fn create_vertex_buffer<T: bytemuck::Pod>(
    device: &wgpu::Device,
    vertices: &[T],
) -> wgpu::Buffer {
    // wgpu rejects 0-size vertex buffers (`set_vertex_buffer` panics on an
    // empty slice). Pad with one zero vertex so an empty frame still has a
    // valid buffer; the draw path's `count == 0` guard never draws it.
    let bytes = bytemuck::cast_slice(vertices);
    let pad = vec![0_u8; size_of::<T>()];
    let contents: &[u8] = if bytes.is_empty() { &pad } else { bytes };
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("glyph vertices"),
        contents,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
    })
}

/// Group 0 for all pipelines.
///
/// The view uniform at binding 0.
fn create_viewport_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("viewport bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        }],
    })
}

/// A buffer plus its single-entry bind group.
fn create_buffer(
    device: &wgpu::Device,
    label: &str,
    contents: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents,
        usage,
    })
}

/// The atlas sampler: clamp-to-edge, nearest, one sample.
pub fn create_atlas_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

/// Whether a cached atlas texture is the 1×1 empty-atlas stand-in, which
/// must be replaced when glyphs arrive.
const fn is_dummy_atlas_page(width: u32, height: u32) -> bool {
    width == 1 && height == 1
}

/// Upload only the dirty sub-rect of each atlas page, reusing textures;
/// returns the bind groups.
pub fn upload_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pixmaps: &[Arc<Pixmap>],
    dirty_pages: &[u32],
    textures: &mut Vec<wgpu::Texture>,
    glyph_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> Vec<wgpu::BindGroup> {
    // A surface with no content yet still draws overlay glyphs (scrollbar /
    // split lines) with page_index 0. Keep one dummy atlas page so the draw
    // has a valid bind group instead of hitting `atlas_bgs len=0`. The overlay
    // never samples it, so no texture data needs to be uploaded.
    if pixmaps.is_empty() {
        if textures.is_empty() {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("dummy atlas"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            textures.push(tex);
        }
    } else {
        // Replace the 1×1 dummy (no COPY_DST) rather than truncating: when
        // pixmaps.len() == textures.len() (both 1), `truncate` keeps the
        // dummy and the full-page write below panics on the missing COPY_DST.
        let has_dummy = textures
            .first()
            .is_some_and(|t| is_dummy_atlas_page(t.width(), t.height()));
        if has_dummy {
            log::trace!(target:
                "atlas",
                "dropping dummy, creating {} real page(s)",
                pixmaps.len()
            );
            textures.clear();
        } else {
            textures.truncate(pixmaps.len());
        }
    }

    // New pages are created with their data uploaded (`create_page_tex`), so only
    // the existing pages glifo marked dirty re-upload here. glifo tracks those at
    // the source (new glyphs, evicted-cleared regions), and the atlas is the only
    // store of glyph pixels.
    while textures.len() < pixmaps.len() {
        textures.push(create_page_tex(
            device,
            queue,
            pixmaps[textures.len()].as_ref(),
        ));
    }
    for &page in dirty_pages {
        let Some(p) = pixmaps.get(page as usize) else {
            continue;
        };
        let Some(tex) = textures.get(page as usize) else {
            continue;
        };
        upload_full_page(queue, tex, p);
    }

    // Recreate bind groups (cheap); a dirty-page upload reuses the same
    // textures but recreating the bind groups keeps the callers simple.
    use rayon::prelude::*;
    textures
        .par_iter()
        .map(|t| {
            let v = t.create_view(&wgpu::TextureViewDescriptor::default());
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("atlas bg"),
                layout: glyph_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&v),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        })
        .collect()
}

/// Uploads a [`View`] uniform into a uniform buffer.
pub fn create_view_buf(device: &wgpu::Device, view: &View) -> wgpu::Buffer {
    create_buffer(
        device,
        "view",
        bytemuck::bytes_of(view),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    )
}

/// The glyph vertex buffer layout.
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
        ],
    }
}

/// The path vertex buffer layout.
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

/// A texture + sampler bind-group layout (the glyph atlas and image
/// pipelines share this shape).
fn create_texture_bgl(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
                // The vertex stage reads `textureDimensions` to derive the uv-atlas size.
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
                visibility: wgpu::ShaderStages::FRAGMENT,
            },
        ],
    })
}

/// The glyph pipeline bind-group layout (atlas texture + sampler).
pub fn create_glyph_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    create_texture_bgl(device, "glyph bgl")
}

/// The image pipeline bind-group layout (image texture + sampler).
pub fn create_image_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    create_texture_bgl(device, "image bgl")
}

/// Builds a render pipeline; the three pipelines differ only in shader and
/// bind-group layout.
fn create_pipeline(
    device: &wgpu::Device,
    label: &str,
    shader_source: &'static str,
    bind_group_layouts: &[Option<&wgpu::BindGroupLayout>],
    vertex_layout: wgpu::VertexBufferLayout<'static>,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(&format!("{label} shader")),
        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(&format!("{label} pipeline layout")),
        bind_group_layouts,
        immediate_size: 0,
    });

    let blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(&format!("{label} pipeline")),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(vertex_layout)],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        multisample: wgpu::MultisampleState {
            count: crate::config::msaa_samples(),
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
        depth_stencil: None,
    })
}

/// Builds the glyph pipeline (mask / color atlas quads).
pub fn create_glyph_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    glyph_bgl: &wgpu::BindGroupLayout,
    viewport_bgl: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        "glyph",
        GLYPH_SHADER,
        &[Some(viewport_bgl), Some(glyph_bgl)],
        glyph_buffer_layout(),
        format,
    )
}

/// Vector-shape pipeline (solid rects / lines / rounded SDF shapes). No
/// atlas texture: bind group 0 only (the view).
pub fn create_path_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    viewport_bgl: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        "path",
        PATH_SHADER,
        &[Some(viewport_bgl)],
        path_buffer_layout(),
        format,
    )
}

/// Builds the image pipeline (dedicated RGBA8 texture quads).
pub fn create_image_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    image_bgl: &wgpu::BindGroupLayout,
    viewport_bgl: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        "image",
        IMAGE_SHADER,
        &[Some(viewport_bgl), Some(image_bgl)],
        image_buffer_layout(),
        format,
    )
}

/// Allocates an atlas page texture.
pub fn create_page_tex(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pixmap: &Pixmap,
) -> wgpu::Texture {
    let data = pixmap.data_as_u8_slice().to_vec();
    let w = pixmap.width() as u32;
    let h = pixmap.height() as u32;
    if jetfish_log::Log::enabled() {
        let non_zero = data.iter().filter(|&&b| b != 0).count();
        log::trace!(target:
            "atlas",
            "create_page_tex w={w} h={h} data_len={} non_zero={non_zero}",
            data.len()
        );
    }

    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("atlas"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * w),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );

    tex
}

/// Upload the whole atlas page; a 1 MiB upload only happens when the page
/// changed, removing the CPU mirror.
pub fn upload_full_page(queue: &wgpu::Queue, tex: &wgpu::Texture, pixmap: &Pixmap) {
    let data = pixmap.data_as_u8_slice();
    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    // wgpu requires `bytes_per_row` to be 256-aligned; the pixmap rows are
    // tightly packed (`w * 4`), so copy into a padded buffer.
    let row_bytes = (w * 4).next_multiple_of(256);
    let mut rect = vec![0_u8; row_bytes * h];
    let stride = w * 4;
    for y in 0..h {
        let src = y * stride;
        let dst = y * row_bytes;
        rect[dst..dst + stride].copy_from_slice(&data[src..src + stride]);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rect,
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
}

/// Allocates the MSAA texture (multi-sample resolve target).
pub fn create_msaa_tex(
    device: &wgpu::Device,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("msaa"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: crate::config::msaa_samples(),
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}
