// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: replay a cell log up to a timestamp, then apply a resize width
//! sequence and report cell counts + joined text to find reflow loss.

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use jetfish_replay::parse_log;

fn cell_count(s: &CellScreen) -> usize {
    s.lines.iter().map(|l| l.len()).sum()
}

fn joined_trim(s: &CellScreen) -> String {
    s.lines
        .iter()
        .map(|l| l.text(&s.text, s.offset).trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn main() {
    let path = std::env::args().nth(1).expect("log path");
    let ts: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(7900);
    let widths: Vec<usize> = std::env::args()
        .skip(3)
        .map(|s| s.parse().unwrap())
        .collect();

    let chunks = parse_log(std::path::Path::new(&path)).unwrap();
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(25);
    let mut parser = vtty::Parser::new();
    for c in chunks.iter().filter(|c| c.ts_ms <= ts) {
        parser.advance(&mut s, &c.bytes);
    }
    s.flush();

    println!(
        "start: lines={} cells={} joined_trim_len={}",
        s.lines.len(),
        cell_count(&s),
        joined_trim(&s).len()
    );
    let start_joined = joined_trim(&s);

    for w in widths {
        s.set_cols(w);
        println!(
            "cols={w}: lines={} cells={} joined_trim_len={}",
            s.lines.len(),
            cell_count(&s),
            joined_trim(&s).len()
        );
    }
    println!("content_preserved={}", joined_trim(&s) == start_joined);
}
