// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Split `build_line_layout`'s per-line cost: font-metric measurement vs
//! parley `build_into` (itemize + shape) vs the builder setup.
//!
//! Run: `cargo run --release -p jetfish_cell --example shape_split`

use jetfish_text::Raster;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fastrace::collector::{Config, Reporter, SpanRecord};

use jetfish_layout::build_line_layout;
use jetfish_protocol::{HashMap, Palette, Spans};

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
    let agg = Agg::default();
    let read = agg.clone();
    fastrace::set_reporter(
        agg,
        Config::default().report_interval(Duration::from_millis(1)),
    );

    let mut font_context = jetfish_text::FontManager::shared().context();
    let layout_cx = Raster::shared().layout_context();
    let mut layout_cx = layout_cx.lock().unwrap();
    let palette = Palette::default();
    let spans = Spans::new();

    // A realistic `SCP -r` progress line (~45 chars).
    let text = "src/cell_term/layout.rs 100% 12345 3.3MB/s 00:00";

    // Warm.
    let mut layout = parley::Layout::default();
    let cell_h = jetfish_text::FontManager::measure_natural_line_height(
        None,
        14.0 * 1.0,
    );
    build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        text,
        (0, text.len()),
        &spans,
        jetfish_protocol::Font {
            size: 14.0,
            scale_factor: 1.0,
            ..Default::default()
        },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &palette,
        None,
        &[],
        true,
    );

    let n = 5000;
    let root = fastrace::Span::root(
        "shape_split",
        fastrace::prelude::SpanContext::random(),
    );
    let guard = root.set_local_parent();
    let t = Instant::now();
    for i in 0..n {
        // Vary the filename each iteration like a real stream (cold cache).
        let line =
            format!("src/cell_term/layout_{i:04}.rs 100% 12345 3.3MB/s 00:00");
        let mut layout = parley::Layout::default();
        let cell_h = jetfish_text::FontManager::measure_natural_line_height(
            None,
            14.0 * 1.0,
        );
        build_line_layout(
            &mut layout,
            &mut font_context,
            &mut layout_cx,
            &line,
            (0, line.len()),
            &spans,
            jetfish_protocol::Font {
                size: 14.0,
                scale_factor: 1.0,
                ..Default::default()
            },
            cell_h,
            [1.0; 4],
            [0.0; 4],
            &palette,
            None,
            &[],
            true,
        );
        std::hint::black_box(&layout);
    }
    let wall = t.elapsed();
    drop(guard);
    drop(root);
    fastrace::flush();

    let m = read.map.lock().unwrap();
    let mut entries: Vec<_> = m.iter().map(|(k, v)| (k.clone(), *v)).collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.1.1));
    let total_ns = wall.as_nanos();
    println!(
        "{} lines, wall {:.1} us/line",
        n,
        total_ns as f64 / 1e3 / n as f64
    );
    for (name, (cnt, ns)) in entries {
        println!(
            "  {:<24} {:>6} calls {:>8.1} us/line ({:.1}%)",
            name,
            cnt,
            ns as f64 / 1e3 / n as f64,
            ns as f64 * 100.0 / total_ns as f64
        );
    }
}
