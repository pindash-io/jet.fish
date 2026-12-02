// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Plain flamegraph/samply target.
//!
//! Parse a generated `utf8_mixed` corpus through the cell screen `N` times,
//! no hotpath instrumentation.
//!
//! Run: `samply record ./target/release/examples/flame_utf8`

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn utf8_mixed(total: usize) -> Vec<u8> {
    let mut line = String::new();
    for i in 0..40 {
        line += &format!("ascii{i} ");
        line += "日本語テキスト ";
        line += "🚀✨🎯 ";
        line += "e\u{301} ";
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn main() {
    let raw = utf8_mixed(1 << 20);
    for _ in 0..3000 {
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(25);
        s.reserve_lines(10_000);
        let mut p = vtty::Parser::with_simd();
        p.advance(&mut s, &raw);
        s.flush();
    }
}
