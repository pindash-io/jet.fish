// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pi interactive streaming + auto-scroll, the `ScrollView` following the bottom.
//!
//! ALT screen `80x52`, a full transcript viewport, and the assistant's answer
//! growing word-by-word. When a word wraps past the right margin the viewport
//! scrolls up one row, the whole grid shifts, which is the expensive part of
//! watching Pi stream a long response. Output mirrors `TuiAltScreen`: every
//! frame is `?2026h` ... `?2026l`, rows written as `\x1b[{row};1H\x1b[2K{line}`.
//!
//! Measures the full CPU pipeline against a headless GPU device.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_pi_scroll`

use std::time::Instant;

use glam::{Vec2, Vec4};
use jetfish_engine::{GlyphBatch, Rendering};
use jetfish_gpu::pipeline::{
    GlobalsUniform, GpuContext, GpuSetup, SharedPipeline, create_globals_buf,
};
use jetfish_gpu::{GlyphFrame, GpuState, ScrollAnchor, SharedAtlas, SharedGpu, SurfaceRender};
use jetfish_text::Raster;

const COLS: usize = 80;
const ROWS: usize = 52;

const fn glyph_frame(atlas_gen: u64, cell_h: f32, width: f32, height: f32) -> GlyphFrame {
    GlyphFrame {
        scroll_y: 0.0,
        atlas_gen,
        cell_h,
        viewport_cropped: false,
        is_alt: true,
        anchor: ScrollAnchor::Auto,
        content_overflows: false,
        post_tui: false,
        padding: Vec2::ZERO,
        inner: Vec2::new(width, height),
    }
}

fn main() {
    jetfish_log::init();
    let (mut ct, _tx) = jetfish_term::bench_term();
    ct.0.state.set_rows(ROWS);
    let fs = 14.0_f32 * 2.0;
    let cw = jetfish_text::FontManager::measure_monospace_advance(None, fs).max(1.0);
    let ch = jetfish_text::FontManager::measure_natural_line_height(None, fs).max(1.0);
    ct.0.state.set_cell_size(cw.ceil() as usize, ch.ceil() as usize);
    let setup = b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H\x1b[?2026l";
    ct.0.parser.advance(&mut ct.0.state, setup);
    ct.0.state.flush();

    let width = COLS as f32 * cw;
    let height = ROWS as f32 * ch;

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

    // One viewport of transcript, the last ROWS lines the ScrollView shows.
    let mut lines: Vec<String> = (0..ROWS)
        .map(|i| format!("assistant {i}: plain response text with words and prose"))
        .collect();

    // Pre-fill the grid + warm the atlas.
    {
        let mut chunk = String::from("\x1b[?2026h");
        for (i, l) in lines.iter().enumerate() {
            chunk.push_str(&format!("\x1b[{};1H\x1b[2K{l}\x1b[0m\x1b]8;;\x07", i + 1));
        }
        chunk.push_str("\x1b[?2026l");
        ct.0.parser.advance(&mut ct.0.state, chunk.as_bytes());
        ct.0.state.flush();
        let _ = ct.layout(width, 0.0, height).unwrap();
        let _ = Raster::shared().drain(1);
        let GlyphBatch { glyphs, pixmaps: atlas } = ct.layout(width, 0.0, height).unwrap();
        surface.update_glyphs(
            &mut gpu,
            0,
            1.0,
            &glyphs,
            &atlas,
            &[],
            glyph_frame(Raster::shared().generation(), ch, width, height),
            Vec::new(),
            Vec::new(),
        );
        surface.render(&gpu, &target, None, Vec4::new(0.0, 0.0, 1280.0, 900.0), true);
    }

    // Warm the streaming words too, so the timed loop's drain is a no-op,
    // new glyphs would need unique atlas ownership while `atlas` is alive.
    // Keep the mock `lines` in sync with the terminal: grow `lines[last]`.
    {
        for w in 0..16 {
            let token = format!(" word{w} more text");
            let wrapped =
                lines.last().is_some_and(|l| l.chars().count() + token.chars().count() > COLS);
            if wrapped {
                lines.remove(0);
                lines.push(String::new());
            }
            lines.last_mut().unwrap().push_str(&token);
            let mut chunk = String::from("\x1b[?2026h");
            if wrapped {
                for (r, l) in lines.iter().enumerate() {
                    chunk.push_str(&format!("\x1b[{};1H\x1b[2K{l}\x1b[0m\x1b]8;;\x07", r + 1));
                }
            } else {
                chunk.push_str(&format!(
                    "\x1b[{};1H\x1b[2K{}\x1b[0m\x1b]8;;\x07",
                    ROWS,
                    lines.last().unwrap()
                ));
            }
            chunk.push_str("\x1b[?2026l");
            ct.0.parser.advance(&mut ct.0.state, chunk.as_bytes());
            ct.0.state.flush();
            let _ = ct.layout(width, 0.0, height).unwrap();
            let _ = Raster::shared().drain(1);
            let _ = ct.layout(width, 0.0, height).unwrap();
        }
    }

    let frames = 10_000;
    let mut t_parse = 0_u128;
    let mut t_layout = 0_u128;
    let mut t_drain = 0_u128;
    let mut t_build = 0_u128;
    let mut t_render = 0_u128;
    for word in 0..frames {
        // Grow the streaming answer word by word.
        let token = format!(" word{word} more text");
        let wrapped =
            lines.last().is_some_and(|l| l.chars().count() + token.chars().count() > COLS);
        if wrapped {
            // The row is full: the viewport scrolls up one, top row dropped,
            // and the answer continues on a fresh bottom row.
            lines.remove(0);
            lines.push(String::new());
        }
        lines.last_mut().unwrap().push_str(&token);

        // Differential output like `TuiAltScreen.doRender`: sync-wrapped `CUP`
        // rewrites of only the changed rows. A scroll rewrites the whole grid;
        // a plain stream rewrites only the last row.
        let mut frame = String::from("\x1b[?2026h");
        if wrapped {
            for (r, l) in lines.iter().enumerate() {
                frame.push_str(&format!("\x1b[{};1H\x1b[2K{l}\x1b[0m\x1b]8;;\x07", r + 1));
            }
        } else {
            frame.push_str(&format!(
                "\x1b[{};1H\x1b[2K{}\x1b[0m\x1b]8;;\x07",
                ROWS,
                lines.last().unwrap()
            ));
        }
        frame.push_str("\x1b[?2026l");

        let t0 = Instant::now();
        ct.0.parser.advance(&mut ct.0.state, frame.as_bytes());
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
            0,
            1.0,
            &glyphs,
            &atlas,
            &[],
            glyph_frame(Raster::shared().generation(), ch, width, height),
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
