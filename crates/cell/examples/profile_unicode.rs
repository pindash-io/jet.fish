// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Unicode-grapheme streaming profile: the witty `unicode_grapheme` payload
//! shape (CJK, combining marks, ZWJ families, emoji, box drawing) parsed
//! through the cell screen.

use std::time::Instant;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const TARGET: usize = 5 * 1024 * 1024;
const COLS: usize = 120;
const ROWS: usize = 40;

const TOKENS: &[&str] = &[
    "漢",
    "字",
    "日",
    "本",
    "語",
    "端",
    "末",
    "cafe\u{301}",
    "na\u{ef}ve",
    "a\u{308}\u{323}",
    "\u{1f469}\u{200d}\u{1f4bb}",
    "\u{1f680}",
    "\u{2764}\u{fe0f}",
    "┌─┬─┐",
    "│█▓▒│",
    "└─┴─┘",
    "ascii",
    "test",
];

fn unicode_grapheme(target: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target + 64);
    let mut idx = 0usize;
    while out.len() < target {
        for j in 0..14 {
            if j > 0 {
                out.push(b' ');
            }
            out.extend_from_slice(TOKENS[idx % TOKENS.len()].as_bytes());
            idx += 1;
        }
        out.extend_from_slice(b"\r\n");
    }
    out.truncate(target);
    out
}

fn main() {
    let payload = unicode_grapheme(TARGET);
    let iters = 10;

    // bulk parse
    let mut total = 0.0;
    for _ in 0..iters {
        let mut s = CellScreen::new(Grid::new(COLS, 0));
        s.set_rows(ROWS);
        s.reserve_lines(10_000);
        let mut p = vtty::Parser::new();
        let t0 = Instant::now();
        p.advance(&mut s, &payload);
        s.flush();
        total += TARGET as f64 / (1024.0 * 1024.0) / (t0.elapsed().as_secs_f64());
    }
    println!("unicode bulk parse:     {:8.1} MiB/s", total / iters as f64);

    // chunked parse (1 KiB)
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
    println!("unicode chunked parse:  {:8.1} MiB/s", total / iters as f64);
}
