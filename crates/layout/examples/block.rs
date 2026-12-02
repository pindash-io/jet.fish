// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Block Elements (U+2580..U+259F) in the cell. Solid blocks are path fills;
//! the shades keep the glyph and overhang unless pinned to the grid.
//!
//! Run: `cargo run -p jetfish_layout --example block`

mod common;

fn main() {
    let text: String = (0x2580..=0x259F).filter_map(char::from_u32).collect();
    let primitives = common::render(&text, &common::Line::DEFAULT);
    println!("{text:?} in a {} px cell", common::CELL_W);
    common::print(&primitives);
}
