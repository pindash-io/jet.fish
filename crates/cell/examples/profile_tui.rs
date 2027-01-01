// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Alt-screen TUI streaming profile: the witty `alt_screen_tui` shape
//! (CUP + SGR + text + EL erase + SGR reset per frame).

use std::time::Instant;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const TARGET: usize = 5 * 1024 * 1024;
const COLS: usize = 120;
const ROWS: usize = 40;
const ALPHA: &[u8; 62] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

fn alt_screen_tui(target: usize, rows: usize, cols: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target + 64);
    out.extend_from_slice(b"\x1b[?1049h\x1b[2J\x1b[H");
    let max_row = rows.max(1);
    let max_col = (cols / 2).max(1);
    let mut frame = 0usize;
    while out.len() < target {
        let row = 1 + (frame * 17 + 5) % max_row;
        let col = 1 + (frame * 31 + 7) % max_col;
        let color = 31 + (frame % 7);
        let mut txt = String::with_capacity(24);
        for i in 0..24 {
            txt.push(ALPHA[(frame * 37 + i * 13) % ALPHA.len()] as char);
        }
        out.extend_from_slice(format!("\x1b[{row};{col}H\x1b[1;{color}m").as_bytes());
        out.extend_from_slice(b"[0000] ");
        out.extend_from_slice(txt.as_bytes());
        out.extend_from_slice(b"\x1b[K\x1b[0m");
        frame += 1;
    }
    out.truncate(target);
    out
}

fn main() {
    let payload = alt_screen_tui(TARGET, ROWS, COLS);
    let iters = 20;
    let mut total = 0.0;
    for _ in 0..iters {
        let mut s = CellScreen::new(Grid::new(COLS, 0));
        s.set_rows(ROWS);
        s.reserve_lines(10_000);
        let mut p = vtty::Parser::new();
        let t0 = Instant::now();
        for c in payload.chunks(1024) {
            p.advance(&mut s, c);
        }
        s.flush();
        total += TARGET as f64 / (1024.0 * 1024.0) / (t0.elapsed().as_secs_f64());
    }
    println!("alt_tui chunked parse:  {:8.1} MiB/s", total / iters as f64);
}
