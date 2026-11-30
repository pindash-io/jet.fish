// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Nerd Font private-use icons measured in the cell.
//!
//! A 1-cell icon is scaled down to fit (its ink is wider than the cell), while
//! box drawing and Powerline separators keep their natural ink on purpose. The
//! line mixes an icon, a Powerline-adjacent glyph, and a colon so the three
//! fitting rules sit next to each other.
//!
//! Run: `cargo run -p jetfish_text --example icon`

mod common;

fn main() {
    let text = "\u{f0ce1}:\u{e623}:";
    for c in text.chars() {
        println!(
            "char U+{:X} cell_width={:?}",
            c as u32,
            vtty_width::cell_width(c)
        );
    }
    common::print(&common::render(text, &common::Line::DEFAULT));
}
