// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Dumps the cell screen's per-cell attrs for a recording, one line per cell.
//!
//! Run: `cargo run -p jetfish_cell --example span -- [recording]`, defaulting
//! to the `combining_mark_span` divergence fixture.

use jetfish_cell::CellScreen;
use jetfish_color::base16::{DEFAULT_BG, DEFAULT_FG};
use jetfish_geometry::Grid;

fn main() {
    let default = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../replay/tests/fixtures/apps/divergence/combining_mark_span.in"
    );
    let bytes = std::fs::read(std::env::args().nth(1).unwrap_or_else(|| default.into())).unwrap();

    let mut cell = CellScreen::new(Grid::new(80, 0));
    cell.set_rows(25);
    let mut cp = vtty::Parser::new();
    cp.advance(&mut cell, &bytes);
    cell.flush();

    let fg = DEFAULT_FG;
    let bg = DEFAULT_BG;
    for row in 0..2 {
        let vcells = cell.visible_cells_at(row);
        let mut col = 0;
        for vc in &vcells {
            let attrs = vc.attrs(&cell.styles);
            let rf = cell.resolve_fg(&attrs, fg, bg);
            let rb = cell.resolve_bg(&attrs, fg, bg);
            println!(
                "row {row} col {col}..{}: fg={rf:06x} bg={rb:06x} attrs={:?}",
                col + vc.width() as usize - 1,
                attrs,
            );
            col += vc.width() as usize;
        }
    }
    println!("cursor=({},{})", cell.cursor_row(), cell.cursor_col());
}
