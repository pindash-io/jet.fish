// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! hotpath-rs profile of the buffered non-ASCII print path: the
//! `utf8_mixed` corpus from `vtty_vs_libghostty` (ASCII + CJK + emoji +
//! combining marks), the 0.65× case against libghostty-vt.
//!
//! Run: `cargo run --release -p jetfish_cell --example prof_cell_utf8 --features hotpath`

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

/// The `utf8_mixed` corpus generator, inlined from `vtty_vs_libghostty`.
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

#[hotpath::main(functions_limit = 40)]
fn main() {
    let raw = utf8_mixed(1 << 20);
    for _ in 0..300 {
        // Match the production path (`cell_term` calls `set_rows` then
        // `reserve_lines(scrollback_lines())`).
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(25);
        s.reserve_lines(10_000);
        let mut p = vtty::Parser::with_simd();
        p.advance(&mut s, &raw);
        s.flush();
    }
}
