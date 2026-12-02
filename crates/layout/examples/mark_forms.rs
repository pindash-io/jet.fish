// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Combining-mark placement, intact against ZWSP-split.
//!
//! A GPOS anchor attaches at zero width, the breaker gives the mark its own
//! cell.
//!
//! Run: `cargo run -p jetfish_layout --example mark_forms`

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
