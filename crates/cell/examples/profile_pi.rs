// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The Pi TUI streaming case: `80x52` alt screen, the cursor streaming along a
//! row, the full parse + flush + layout + drain per frame.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_pi`

use std::time::Instant;

use jetfish_engine::Rendering;
use jetfish_text::Raster;

fn main() {
    jetfish_log::init();
    let (mut ct, _tx) = jetfish_term::bench_term();
    // The Pi TUI's grid, about `80x52`, the log shows `row=51`.
    ct.0.state.set_rows(52);
    let setup = b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H\x1b[?2026l";
    ct.0.parser.advance(&mut ct.0.state, setup);
    ct.0.state.flush();

    let cell_w = ct.0.cell_size().x;
    let cell_h = ct.0.cell_size().y;
    let mut chunk = Vec::new();
    let mut t_parse = 0_u128;
    let mut t_layout = 0_u128;
    let mut t_drain = 0_u128;
    for i in 0..50_000 {
        // Stream along row 51, 1-based, updating a status/progress region.
        let col = 18 + (i % 65);
        let text = format!("\x1b[51;1Hstream {i:>6} {:>3}%", i % 100);
        chunk.clear();
        chunk.extend_from_slice(text.as_bytes());
        let t0 = Instant::now();
        ct.0.parser.advance(&mut ct.0.state, &chunk);
        ct.0.state.flush();
        t_parse += t0.elapsed().as_nanos();
        let t0 = Instant::now();
        let _ = ct.layout(80.0 * cell_w, 0.0, 52.0 * cell_h).unwrap();
        t_layout += t0.elapsed().as_nanos();
        let t0 = Instant::now();
        let _ = Raster::shared().drain(1);
        t_drain += t0.elapsed().as_nanos();
        let _ = col;
    }
    log::info!(
        "parse+flush: {:.3}s  layout: {:.3}s  drain: {:.3}s",
        t_parse as f64 / 1e9,
        t_layout as f64 / 1e9,
        t_drain as f64 / 1e9
    );
}
