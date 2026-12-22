// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Verifies the dominant full-redraw CPU cost: the per-line shaping
//! (`build_line_layout` → parley `build_into`).
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_shape`
//!
//! Expected: ~10–15 µs per 65-char ASCII line (harfrust shaping), which is the
//! 90%-of-frame layout cost measured by `profile_alt`.

use std::time::Instant;

use jetfish_color::Palette;
use jetfish_layout::build_line_layout;
use jetfish_protocol::Spans;
use jetfish_text::Raster;

fn main() {
    let mut font_context = jetfish_text::FontManager::shared().context();
    let layout_cx = Raster::shared().layout_context();
    let mut layout_cx = layout_cx.lock().unwrap();
    let palette = Palette::default();
    let spans = Spans::new();

    // A realistic 65-char line, like a `profile_alt` row.
    let text = "row 02 frame 1234567 the quick brown fox jumps over the lazy dog 456";

    // Warm: resolve fonts, register ligature pairs, fill caches.
    let mut layout = parley::Layout::default();
    let cell_h = jetfish_text::FontManager::measure_natural_line_height(None, 14.0 * 2.0);
    build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        text,
        (0, text.len()),
        &spans,
        jetfish_geometry::Font { size: 14.0, scale_factor: 2.0, ..Default::default() },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &palette,
        None,
        &[],
        true,
    );

    let n = 50_000;
    let t = Instant::now();
    for i in 0..n {
        let line = format!("row 02 frame {i:07} the quick brown fox jumps over the lazy dog 456");
        let mut layout = parley::Layout::default();
        build_line_layout(
            &mut layout,
            &mut font_context,
            &mut layout_cx,
            &line,
            (0, line.len()),
            &spans,
            jetfish_geometry::Font { size: 14.0, scale_factor: 2.0, ..Default::default() },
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
    println!(
        "{} lines, {:.2} us/line shaping (full-redraw row cost, 52 rows -> {:.0} us/frame)",
        n,
        wall.as_nanos() as f64 / 1e3 / n as f64,
        wall.as_nanos() as f64 / 1e3 / n as f64 * 52.0,
    );
}
