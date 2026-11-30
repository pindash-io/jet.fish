// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Block Elements (`░ ▒ ▓ █`) measured in the cell.
//!
//! Lilex draws the shades with a negative left bearing (`░` −24, `▒` −36,
//! `▓` −54) at a fractional advance (16.8 px against the ceil'd 17 px cell), so
//! they overhang their cell unless the quad is pinned to the grid. Solid blocks
//! are `Solid` path fills, not rasterized glyphs; the shades keep the glyph,
//! scaled to the cell.
//!
//! Run: `cargo run -p jetfish_text --example block`

mod common;

fn main() {
    let text = "░▒▓█│";
    let primitives = common::render(text, &common::Line::DEFAULT);
    println!("{text:?} in a {} px cell", common::CELL_W);
    common::print(&primitives);
}
