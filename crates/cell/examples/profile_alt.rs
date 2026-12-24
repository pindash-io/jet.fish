// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The ALT-screen streaming case, the Pi TUI workload: an `80x52` alt screen
//! redrawing a full frame every tick, timing the whole CPU pipeline:
//! parse+flush -> layout -> raster drain -> GPU clip/build/upload -> draw encode.
//!
//! Runs against a headless GPU device, no window/surface, so every phase,
//! including the vertex build, buffer upload and command encoding, is
//! measured as CPU work, which is what a Pi with a weak GPU shows.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_alt`

use std::time::Instant;

use glam::{Vec2, Vec4};
use jetfish_engine::{GlyphBatch, Rendering};
use jetfish_gpu::pipeline::{
    GlobalsUniform, GpuContext, GpuSetup, SharedPipeline, create_globals_buf,
};
use jetfish_gpu::{GlyphFrame, GpuState, ScrollAnchor, SharedAtlas, SharedGpu, SurfaceRender};
use jetfish_text::Raster;

fn main() {
    jetfish_log::init();
    // 80×52 alt screen, like the Pi TUI grid.
    let (mut ct, _tx) = jetfish_term::bench_term();
    ct.0.state.set_rows(52);
    // `bench_term` leaves the cell size at its default; resolve it from the
    // real font so the layout sees the same monospace cell the app does.
    let fs = 14.0_f32 * 2.0;
    let cw = jetfish_text::FontManager::measure_monospace_advance(None, fs).max(1.0);
    let ch = jetfish_text::FontManager::measure_natural_line_height(None, fs).max(1.0);
    ct.0.state.set_cell_size(cw.ceil() as usize, ch.ceil() as usize);
    let setup = b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H\x1b[?2026l";
    ct.0.parser.advance(&mut ct.0.state, setup);
    ct.0.state.flush();

    let cell_w = ct.0.cell_size().x;
    let cell_h = ct.0.cell_size().y;
    let width = 80.0 * cell_w;
    let height = 52.0 * cell_h;

    // A headless GPU device + renderer: no window, no swapchain, so the
    // vertex build, buffer upload and draw encoding are all measured on the
    // CPU where they run.
    let ctx = GpuContext::new(None).expect("headless GPU device");
    let globals = GlobalsUniform::default();
    let shared = SharedGpu {
        pipeline: std::sync::Arc::new(SharedPipeline::new(
            &ctx.device,
            wgpu::TextureFormat::Rgba8Unorm,
        )),
        atlas: std::sync::Arc::new(std::sync::Mutex::new(SharedAtlas::empty())),
        globals_buf: create_globals_buf(&ctx.device, &globals),
    };
    let mut gpu = GpuState::new(
        GpuSetup { device: &ctx.device, queue: &ctx.queue, window: None },
        shared,
        512,
        512,
    );
    let mut surface = SurfaceRender::create([0.0, 0.0, 0.0, 1.0]);
    surface.init_view(&gpu);
    let target = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench target"),
        size: wgpu::Extent3d { width: 1280, height: 900, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });

    // One frame of the TUI: every row changes each tick, so the layout cache
    // misses and the whole 52 rows re-layout `—` the streaming cost.
    let mut chunk = String::with_capacity(4096);
    let build_frame = |chunk: &mut String, i: usize| {
        chunk.clear();
        chunk.push_str("\x1b[H\x1b[?25l");
        for row in 0..52 {
            chunk.push_str(&format!(
                "\x1b[{};1Hrow {:02} frame {:>7} the quick brown fox jumps over the lazy dog {:03}\x1b[K",
                row + 1,
                row,
                i,
                i % 1000,
            ));
        }
    };
    let frame = || GlyphFrame {
        scroll_y: 0.0,
        atlas_gen: Raster::shared().generation(),
        cell_h,
        viewport_cropped: false,
        is_alt: true,
        anchor: ScrollAnchor::Auto,
        content_overflows: false,
        post_tui: false,
        padding: Vec2::ZERO,
        inner: Vec2::new(width, height),
    };

    // Warm up: rasterize every glyph and fill the layout/vertex caches so the
    // timed loop measures steady-state streaming, not cold glyph misses.
    for i in 0..200 {
        build_frame(&mut chunk, i);
        ct.0.parser.advance(&mut ct.0.state, chunk.as_bytes());
        ct.0.state.flush();
        let _ = ct.layout(width, 0.0, height).unwrap();
        let _ = Raster::shared().drain(1);
        let GlyphBatch { glyphs, pixmaps: atlas } = ct.layout(width, 0.0, height).unwrap();
        surface.update_glyphs(
            &mut gpu,
            i as u64,
            1.0,
            &glyphs,
            &atlas,
            &[],
            frame(),
            Vec::new(),
            Vec::new(),
        );
        surface.render(&gpu, &target, None, Vec4::new(0.0, 0.0, 1280.0, 900.0), true);
    }

    let frames = 10_000;
    let mut t_parse = 0_u128;
    let mut t_layout = 0_u128;
    let mut t_drain = 0_u128;
    let mut t_build = 0_u128;
    let mut t_render = 0_u128;
    for i in 0..frames {
        build_frame(&mut chunk, i);

        let t0 = Instant::now();
        ct.0.parser.advance(&mut ct.0.state, chunk.as_bytes());
        ct.0.state.flush();
        t_parse += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let GlyphBatch { glyphs, pixmaps: atlas } = ct.layout(width, 0.0, height).unwrap();
        t_layout += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let _ = Raster::shared().drain(1);
        t_drain += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        surface.update_glyphs(
            &mut gpu,
            i as u64,
            1.0,
            &glyphs,
            &atlas,
            &[],
            frame(),
            Vec::new(),
            Vec::new(),
        );
        t_build += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        surface.render(&gpu, &target, None, Vec4::new(0.0, 0.0, 1280.0, 900.0), true);
        t_render += t0.elapsed().as_nanos();
    }

    let us = |t: u128| t as f64 / frames as f64 / 1e3;
    log::info!(
        "frames={frames}  per-frame: parse+flush={:.2}us  layout={:.2}us  drain={:.2}us  build+upload={:.2}us  render={:.2}us",
        us(t_parse),
        us(t_layout),
        us(t_drain),
        us(t_build),
        us(t_render),
    );
}
