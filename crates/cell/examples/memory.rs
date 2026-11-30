// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Report the cell screen's memory for the real `assets/fixtures/cell/lorem.txt`
//! stream, with and without scrollback trimming.
//!
//! Run: `cargo run -p jetfish_cell --example memory`

use jetfish_cell::CellScreen;
use jetfish_protocol::Grid;

fn feed(s: &mut CellScreen, bytes: &[u8], trim: Option<usize>) {
    let mut p = vtty::Parser::new();
    // Stream in PTY-sized chunks, trimming every chunk like the engine's
    // periodic trim: the same shape as the differential fuzz scan.
    for chunk in bytes.chunks(4096) {
        p.advance(s, chunk);
        s.flush();
        if let Some(max) = trim {
            let _ = s.trim_scrollback(max);
        }
    }
    s.flush();
}

fn main() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fixtures/cell/lorem.txt"
    );
    let bytes =
        std::fs::read(path).expect("read assets/fixtures/cell/lorem.txt");

    let mut s = CellScreen::new(Grid::new(80, 24));
    s.set_rows(24);
    feed(&mut s, &bytes, None);
    println!("lorem (no trim): {}", s.memory_usage());

    let mut s = CellScreen::new(Grid::new(80, 24));
    s.set_rows(24);
    feed(&mut s, &bytes, Some(200));
    println!("lorem (trim 200): {}", s.memory_usage());
}
