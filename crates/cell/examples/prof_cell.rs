// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! hotpath-rs profile of the cell screen hot path.
//!
//! Run: `cargo run --release -p jetfish_cell --example prof_cell --features hotpath`

use jetfish_cell::CellScreen;
use jetfish_protocol::Grid;

#[hotpath::main(functions_limit = 40)]
fn main() {
    let raw = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fixtures/cell/lorem.txt"
    ))
    .unwrap();
    for _ in 0..300 {
        // Match the production path (`cell_term` calls `set_rows` then
        // `reserve_lines(scrollback_lines())`): without the reserve the
        // profile measures amortized Vec/String growth, not the steady state.
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(25);
        s.reserve_lines(10_000);
        let mut p = vtty::Parser::new();
        p.advance(&mut s, &raw);
        s.flush();
    }
}
