// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The scrolling streaming case, herdr / SCP / `yes`: one new line appended
//! per tick, the buffer scrolls up, so only the new line re-shapes while the
//! old lines just shift their y by one cell.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_stream`

use std::time::Instant;

use jetfish_engine::Rendering;
use jetfish_text::Raster;

fn main() {
    jetfish_log::init();
    let (mut ct, _tx) = jetfish_term::bench_term();
    ct.0.state.set_rows(52);
    let setup = b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H";
    ct.0.parser.advance(&mut ct.0.state, setup);
    ct.0.state.flush();

    let cell_w = ct.0.cell_size().x;
    let cell_h = ct.0.cell_size().y;
    let width = 80.0 * cell_w;

    // Pre-fill 52 lines so every visible row is occupied before the timed
    // loop, otherwise the first 52 frames would each be a fresh line.
    for i in 0..52 {
        let text = format!("prefill line {i:02} the quick brown fox jumps over the lazy dog\n");
        ct.0.parser.advance(&mut ct.0.state, text.as_bytes());
        ct.0.state.flush();
    }
    let _ = ct.layout(width, 0.0, 52.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);

    // Reset the shape-miss counter before the timed loop so we can confirm
    // only the one new line re-shapes each frame.
    let _ = jetfish_term::take_shape_misses();

    let frames = 50_000;
    let mut t_parse = 0_u128;
    let mut t_layout = 0_u128;
    let mut t_drain = 0_u128;
    for i in 0..frames {
        // One new line; the terminal scrolls the rest up by one row.
        let text = format!("stream {i:>6} the quick brown fox jumps over the lazy dog\n");
        let t0 = Instant::now();
        ct.0.parser.advance(&mut ct.0.state, text.as_bytes());
        ct.0.state.flush();
        t_parse += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let _ = ct.layout(width, 0.0, 52.0 * cell_h).unwrap();
        t_layout += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let _ = Raster::shared().drain(1);
        t_drain += t0.elapsed().as_nanos();
    }

    let us = |t: u128| t as f64 / frames as f64 / 1e3;
    let shape_misses = jetfish_term::take_shape_misses();
    log::info!(
        "frames={frames}  shape_misses={shape_misses} ({:.2}/frame)  per-frame: parse+flush={:.2}us  layout={:.2}us  drain={:.2}us",
        shape_misses as f64 / frames as f64,
        us(t_parse),
        us(t_layout),
        us(t_drain),
    );
}
