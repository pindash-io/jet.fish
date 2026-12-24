// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Breaks the glyph-rasterization + atlas-upload cost into its phases:
//! `fill_glyphs` / `prepare_glyph_cache` / `maintain_glyph_cache` /
//! `collect_dirty_pages` (the CPU raster fill) versus `upload_atlas` /
//! `upload_layer` (the GPU texture upload).
//!
//! Each frame streams one line of brand-new CJK glyphs so the atlas keeps
//! churning: every line rasterizes ~40 new glyphs and dirties their pages.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_raster`

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fastrace::collector::{Config, Reporter, SpanRecord};
use jetfish_engine::Rendering;
use jetfish_protocol::HashMap;
use jetfish_text::Raster;

#[derive(Default, Clone)]
struct Agg {
    map: Arc<Mutex<HashMap<String, (u64, u128)>>>,
}

impl Reporter for Agg {
    fn report(&mut self, spans: Vec<SpanRecord>) {
        let mut m = self.map.lock().unwrap();
        for s in spans {
            let e = m.entry(s.name.into_owned()).or_insert((0, 0));
            e.0 += 1;
            e.1 += s.duration_ns as u128;
        }
    }
}

fn main() {
    jetfish_log::init();
    let agg = Agg::default();
    let read = agg.clone();
    fastrace::set_reporter(agg, Config::default().report_interval(Duration::from_millis(1)));

    // Headless GPU: the device/queue for the atlas upload, and the shared
    // pipeline for its bind-group layout + sampler.
    let gpu = jetfish_gpu::pipeline::GpuContext::new(None).expect("GPU");
    let pipeline =
        jetfish_gpu::pipeline::SharedPipeline::new(&gpu.device, wgpu::TextureFormat::Bgra8Unorm);
    let mut atlas_texture: Option<wgpu::Texture> = None;
    let mut atlas_scratch: Vec<u8> = Vec::new();

    let (mut ct, _tx) = jetfish_term::bench_term();
    ct.0.state.set_rows(52);
    let setup = b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H";
    ct.0.parser.advance(&mut ct.0.state, setup);
    ct.0.state.flush();

    let cell_w = ct.0.cell_size().x;
    let cell_h = ct.0.cell_size().y;
    let width = 80.0 * cell_w;

    // Pre-fill 52 visible rows so only the new line re-shapes each frame.
    for i in 0..52 {
        let text = format!("prefill line {i:02} the quick brown fox jumps over the lazy dog\n");
        ct.0.parser.advance(&mut ct.0.state, text.as_bytes());
        ct.0.state.flush();
    }
    let _ = ct.layout(width, 0.0, 52.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(4);

    // A rotating corpus of brand-new CJK glyphs: 40 per line fill 80 cells.
    let corpus: Vec<char> = (0x4E00..0x6FFF).map(char::from_u32).map(Option::unwrap).collect();
    let line_for = |i: usize| {
        let start = (i * 40) % corpus.len();
        let mut s = String::with_capacity(41);
        for k in 0..40 {
            s.push(corpus[(start + k) % corpus.len()]);
        }
        s.push('\n');
        s
    };

    let frames = 2000;
    let mut t_parse = 0_u128;
    let mut t_layout = 0_u128;
    let mut t_drain = 0_u128;
    let mut t_upload = 0_u128;
    let mut dirty_sum = 0_u64;

    let root = fastrace::Span::root("profile_raster", fastrace::prelude::SpanContext::random());
    let guard = root.set_local_parent();
    let t = Instant::now();
    for i in 0..frames {
        let text = line_for(i);

        let t0 = Instant::now();
        ct.0.parser.advance(&mut ct.0.state, text.as_bytes());
        ct.0.state.flush();
        t_parse += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let _ = ct.layout(width, 0.0, 52.0 * cell_h).unwrap();
        t_layout += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let _ = Raster::shared().drain(4);
        t_drain += t0.elapsed().as_nanos();

        // Re-upload the dirty pages, mirroring `update_glyphs`.
        let pixmaps = {
            let res = Raster::shared().resources();
            let res = jetfish_globals::lock(&res);
            res.pixmaps().unwrap_or_default()
        };
        let dirty = Raster::shared().take_dirty_pages();
        dirty_sum += dirty.len() as u64;
        let t0 = Instant::now();
        let _ = jetfish_gpu::pipeline::upload_atlas(
            &gpu.device,
            &gpu.queue,
            &pixmaps,
            &dirty,
            &mut atlas_texture,
            &pipeline.glyph_bgl,
            &pipeline.sampler,
            &mut atlas_scratch,
        );
        t_upload += t0.elapsed().as_nanos();
    }
    let wall = t.elapsed();
    drop(guard);
    drop(root);
    fastrace::flush();

    let us = |t: u128| t as f64 / frames as f64 / 1e3;
    let res = Raster::shared().resources();
    let page_count = jetfish_globals::lock(&res).pixmaps().map_or(0, |p| p.len());
    log::info!(
        "frames={frames}  atlas_pages={page_count}  dirty_pages/frame={:.2}  per-frame: parse+flush={:.2}us  layout={:.2}us  drain={:.2}us  upload={:.2}us",
        dirty_sum as f64 / frames as f64,
        us(t_parse),
        us(t_layout),
        us(t_drain),
        us(t_upload),
    );

    let m = read.map.lock().unwrap();
    let mut entries: Vec<_> = m.iter().map(|(k, v)| (k.clone(), *v)).collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.1.1));
    let total_ns = wall.as_nanos();
    println!("{} frames, wall {:.1} us/frame", frames, total_ns as f64 / 1e3 / frames as f64);
    for (name, (cnt, ns)) in entries {
        println!(
            "  {:<26} {:>6} calls {:>8.1} us/frame ({:.1}%)",
            name,
            cnt,
            ns as f64 / 1e3 / frames as f64,
            ns as f64 * 100.0 / total_ns as f64
        );
    }
}
