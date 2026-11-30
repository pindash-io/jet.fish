// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: `( U+0301`: does the combining acute attach to the paren, and how
//! does it render?
//!
//! Run: `cargo run -p jetfish_cell --example mark_overlap`

use jetfish_cell::CellScreen;
use jetfish_protocol::Grid;

fn main() {
    let mut s = CellScreen::new(Grid::new(20, 0));
    s.set_rows(1);
    let mut p = vtty::Parser::new();
    p.advance(&mut s, "(\u{0301}".as_bytes());
    s.flush();
    let m = s.visible_cells_at(0);
    eprintln!("cells: {}", m.cells.len());
    for (i, c) in m.cells.iter().enumerate() {
        eprintln!(
            "  cell[{i}] ch={:?} width={} combining={:?}",
            c.ch(),
            c.width(),
            m.combining(i),
        );
    }
    eprintln!("text: {:?}", s.lines[0].text(&s.text, s.offset));
}
