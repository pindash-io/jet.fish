// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Combining-mark placement: intact versus ZWSP-split.
//!
//! A mark on a base that has a GPOS anchor attaches at zero width. Splitting
//! the pair with U+200B gives the mark its own cell, which is the fallback the
//! cell model needs when the shaper would otherwise stack the ink.
//!
//! Run: `cargo run -p jetfish_text --example mark_forms`

mod common;

fn main() {
    // base + mark, then the same pair with a zero-width space between them.
    for text in [
        "(\u{301}",
        "(\u{200b}\u{301}",
        "\u{200b}\u{301}",
        "x\u{301}",
        "x\u{200b}\u{301}",
        ".\u{301}",
    ] {
        println!("=== {text:?} ===");
        common::print(&common::render(text, &common::Line::DEFAULT));
    }
}
