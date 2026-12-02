// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Nerd Font private-use icons in the cell.
//!
//! A 1-cell icon scales down to fit, while box drawing and powerline
//! separators keep their natural ink.
//!
//! Run: `cargo run -p jetfish_layout --example icon`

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
