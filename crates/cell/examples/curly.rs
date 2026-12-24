// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: whether the curly-underline `SGR`, `4:3` + `58:2::...` corrupts the
//! colors of the following cells.
//!
//! Run: `cargo run -p jetfish_cell --example curly`

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn main() {
    // nvim diagnostic: curly underline + teal underline color on one word,
    // then a reset + light fg for the next word.
    let input = b"\x1b[4:3m\x1b[58:2::79:214:190m\x1b[38;2;130;170;255m\x1b[48;2;34;36;54mterminal_font_families\x1b(B\x1b[m\x1b[38;2;200;211;245m\x1b[48;2;34;36;54m(";

    let mut s = CellScreen::new(Grid::new(80, 24));
    let mut p = vtty::Parser::new();
    p.advance(&mut s, input);

    let cells = s.visible_cells_at(0);
    for (i, c) in cells.iter().enumerate().take(24) {
        let a = c.attrs(&s.styles);
        println!(
            "col{i:2} {:?} fg={:?} bg={:?} ul={:?} ulcolor={:?}",
            c.ch(),
            a.fg(),
            a.bg(),
            a.underline_style(),
            a.underline_color(),
        );
    }
}
