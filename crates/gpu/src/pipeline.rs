// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! GPU pipeline resources, device setup, bind groups, pipelines and the atlas.

use std::sync::Arc;

use vello_cpu::Pixmap;
use wgpu::util::DeviceExt;

mod uniform;
mod vertex;

pub use uniform::*;
pub use vertex::*;

/// The bundle of resources passed to `GpuState::create`.
pub struct GpuSetup<'a> {
    /// The wgpu device.
    pub device: &'a wgpu::Device,
    /// The wgpu command queue.
    pub queue: &'a wgpu::Queue,
    /// The host window.
    ///
    /// `None` in headless tests.
    pub window: Option<Arc<dyn winit::window::Window>>,
}

/// The pipelines and sampler every surface shares, for glyphs,
/// path shapes and images.
pub struct SharedPipeline {
    /// The glyph, mask / color atlas pipeline.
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
    /// The group 0, the view uniform at binding 0.
    pub viewport_bgl: wgpu::BindGroupLayout,
}

impl SharedPipeline {
    /// Builds the shared pipelines, sampler, and bind-group layouts.
    #[must_use]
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

/// The shared instance/adapter/device/queue.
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
    /// Creates the instance, picks a high-performance adapter, and
    /// requests the shared device.
    pub fn new(
        display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
    ) -> Result<Self, jetfish_protocol::Error> {
        use snafu::ResultExt as _;
        // Linux: Vulkan with gl fallback, primary is Vulkan-only there.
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
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            experimental_features: wgpu::ExperimentalFeatures::default(),
            trace: wgpu::Trace::Off,
            default_queue: wgpu::QueueDescriptor { label: None },
        }))
        .whatever_context::<_, jetfish_protocol::Error>("failed to create GPU device")?;
        Ok(Self { instance, adapter, device, queue })
    }
}

/// Creates the group-0 bind group layout for the view uniform.
fn create_viewport_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("viewport bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
                visibility: wgpu::ShaderStages::VERTEX,
            },
        ],
    })
}

/// Creates a buffer and its single-entry bind group.
pub(crate) fn create_buffer(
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

/// The atlas sampler, clamp-to-edge and linear, one sample.
#[must_use]
pub fn create_atlas_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    })
}

/// Uploads the atlas as a single texture array, one layer per page,
/// re-uploading only the dirty layers. Returns the one bind group.
#[fastrace::trace]
pub fn upload_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pixmaps: &[Arc<Pixmap>],
    dirty_pages: &[u32],
    texture: &mut Option<wgpu::Texture>,
    glyph_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    scratch: &mut Vec<u8>,
) -> Option<wgpu::BindGroup> {
    let layers = pixmaps.len().max(1) as u32;
    let w = pixmaps.first().map_or(1, |p| p.width() as u32);
    let h = pixmaps.first().map_or(1, |p| p.height() as u32);

    // Reuse the texture only when it matches the page size AND has enough
    // layers; the empty-atlas 1×1 stand-in must be replaced once the first
    // real page, e.g. 512×512 arrives, or the full-page upload below would
    // write into a 1×1 texture and stall the GPU.
    let tex = if texture
        .as_ref()
        .is_some_and(|t| t.width() == w && t.height() == h && t.depth_or_array_layers() >= layers)
    {
        let tex = texture.as_ref().expect("checked above");
        for &page in dirty_pages {
            if let Some(p) = pixmaps.get(page as usize) {
                upload_layer(queue, tex, page, p, scratch);
            }
        }
        tex
    } else {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            // Explicitly declare the binding view dimension as a 2D array, so a
            // single-layer, empty/1-page atlas still accepts the `D2Array`
            // view below; otherwise it would be inferred as `D2` and the view
            // creation would fail validation.
            texture_binding_view_dimension: None,
        });
        for (page, p) in pixmaps.iter().enumerate() {
            upload_layer(queue, &tex, page as u32, p, scratch);
        }
        *texture = Some(tex);
        texture.as_ref().expect("just set")
    };

    let view = tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("atlas bg"),
        layout: glyph_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    }))
}

/// Creates the texture + sampler bind-group layout.
fn create_texture_bgl(
    device: &wgpu::Device,
    label: &str,
    view_dimension: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension,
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

/// The glyph pipeline bind-group layout, the atlas texture array + sampler.
#[must_use]
pub fn create_glyph_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    create_texture_bgl(device, "glyph bgl", wgpu::TextureViewDimension::D2Array)
}

/// The image pipeline bind-group layout, image texture + sampler.
#[must_use]
pub fn create_image_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    create_texture_bgl(device, "image bgl", wgpu::TextureViewDimension::D2)
}

/// Builds a render pipeline. The three pipelines differ only in shader
/// and bind-group layout.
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

    // Straight, non-premultiplied alpha: the shaders emit `fg.rgb` unmultiplied,
    // so colour blends by `SrcAlpha` while the alpha channel, already a coverage
    // value, blends by `One`. That pair is exactly `ALPHA_BLENDING`.
    let blend = wgpu::BlendState::ALPHA_BLENDING;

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

/// Builds the glyph pipeline, mask / color atlas quads.
#[must_use]
pub fn create_glyph_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    glyph_bgl: &wgpu::BindGroupLayout,
    viewport_bgl: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        "glyph",
        wesl_core::include_wesl!("glyph"),
        &[Some(viewport_bgl), Some(glyph_bgl)],
        glyph_buffer_layout(),
        format,
    )
}

/// The vector-shape pipeline.
#[must_use]
pub fn create_path_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    viewport_bgl: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        "path",
        wesl_core::include_wesl!("path"),
        &[Some(viewport_bgl)],
        path_buffer_layout(),
        format,
    )
}

/// Builds the image pipeline, dedicated RGBA8 texture quads.
#[must_use]
pub fn create_image_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    image_bgl: &wgpu::BindGroupLayout,
    viewport_bgl: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        "image",
        wesl_core::include_wesl!("image"),
        &[Some(viewport_bgl), Some(image_bgl)],
        image_buffer_layout(),
        format,
    )
}

/// Uploads one atlas page into `layer` of the texture array.
#[fastrace::trace]
pub fn upload_layer(
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    layer: u32,
    pixmap: &Pixmap,
    scratch: &mut Vec<u8>,
) {
    let data = pixmap.data_as_u8_slice();
    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    // wgpu requires `bytes_per_row` to be 256-aligned; the pixmap rows are
    // tightly packed, `w * 4`, so copy into a padded buffer.
    let row_bytes = (w * 4).next_multiple_of(256);
    scratch.clear();
    scratch.resize(row_bytes * h, 0);
    let stride = w * 4;
    for y in 0..h {
        let src = y * stride;
        let dst = y * row_bytes;
        scratch[dst..dst + stride].copy_from_slice(&data[src..src + stride]);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
            aspect: wgpu::TextureAspect::All,
        },
        scratch,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row_bytes as u32),
            rows_per_image: Some(h as u32),
        },
        wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
    );
}

/// Allocates the MSAA texture, multi-sample resolve target.
#[must_use]
pub fn create_msaa_tex(
    device: &wgpu::Device,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("msaa"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: crate::config::msaa_samples(),
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}
