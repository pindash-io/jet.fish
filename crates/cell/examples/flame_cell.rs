// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Plain flamegraph/samply target.
//!
//! Parse `lorem.txt` through the cell screen `N` times (the production
//! `set_rows` + `reserve_lines` path), no hotpath instrumentation.
//!
//! Run: `samply record ./target/release/examples/flame_cell`

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn main() {
    let raw = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fixtures/cell/lorem.txt"
    ))
    .unwrap();
    for _ in 0..10_000 {
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(25);
        s.reserve_lines(10_000);
        let mut p = vtty::Parser::new();
        p.advance(&mut s, &raw);
        s.flush();
    }
}
