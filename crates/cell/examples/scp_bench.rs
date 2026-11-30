// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Stream SCP-style batches (cup-rewritten shifting file list) through a real
//! `CellTerm` and measure layout cost: the `SCP -r` CPU reproduction.
//!
//! Run: `cargo run --release -p jetfish_cell --example scp_bench`

use std::time::Instant;

use glam::U16Vec2;

use vtty::CursorStyle;

use jetfish_cell::{CellConfig, CellTerm};
use jetfish_engine::{Rendering, SpawnConfig};
use jetfish_text::Raster;

const ROWS: usize = 47;
const COLS: usize = 82;

fn scp_batch(start: usize) -> Vec<u8> {
    let mut b = Vec::with_capacity(ROWS * 48 + 32);
    b.extend_from_slice(b"\x1b[?2026h\x1b[?25l");
    for r in 0..ROWS {
        let i = start + r;
        let name = format!("file-{i:04}.rs");
        b.extend_from_slice(
            format!(
                "\x1b[{};19H\x1b[0;39;49m{name} \x1b[{};53H{:5}\x1b[{};61H{}",
                r + 1,
                r + 1,
                i * 7 % 9999,
                r + 1,
                i % 100
            )
            .as_bytes(),
        );
    }
    b.extend_from_slice(b"\x1b[47;81H\x1b[?25h\x1b[?2026l");
    b
}

fn layout_once(term: &mut CellTerm, width: f32) {
    let _ = term.layout(width, 0.0, 1000.0).unwrap();
    if Raster::shared().pending().unwrap_or(false) {
        let _ = Raster::shared().drain();
        let _ = term.layout(width, 0.0, 1000.0).unwrap();
    }
}

fn main() {
    let mut term = CellTerm::new(
        &CellConfig {
            grid: U16Vec2::new(
                u16::try_from(COLS).unwrap(),
                u16::try_from(ROWS).unwrap(),
            ),
            font: jetfish_protocol::Font {
                size: 14.0,
                scale_factor: 1.0,
                ..Default::default()
            },
            cursor_style: CursorStyle::Block,
        },
        &SpawnConfig { cwd: None, command: None },
    )
    .expect("spawn cell term");
    let width = COLS as f32 * term.0.cell_size().x;
    let mut parser = vtty::Parser::new();

    for i in 0..200 {
        parser.advance(&mut term.0.state, &scp_batch(i));
        layout_once(&mut term, width);
    }

    let n = 2000;
    let t = Instant::now();
    for i in 0..n {
        parser.advance(&mut term.0.state, &scp_batch(200 + i));
        layout_once(&mut term, width);
    }
    let wall_us = t.elapsed().as_secs_f64() * 1e6;
    println!(
        "scp stream: {n} batches ({}x{}), avg {:.1} us/layout",
        ROWS,
        COLS,
        wall_us / n as f64
    );
}
