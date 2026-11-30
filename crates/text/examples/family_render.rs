// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A ZWJ family against the same emoji written separately.
//!
//! Both render two 2-cell units, so the ink looks identical; what differs is
//! the cell accounting, which is what cursor, selection, and deletion walk. The
//! ZWJ form is one unit, the separate form two.
//!
//! Run: `cargo run -p jetfish_text --example family_render`

mod common;

fn main() {
    for (label, text) in [("family", "👨\u{200d}👩"), ("separate", "👨👩")]
    {
        let primitives = common::render(text, &common::Line::DEFAULT);
        let visible: Vec<_> = primitives
            .iter()
            .filter(|p| p.size().x > 0.0 && p.size().y > 0.0)
            .collect();
        println!("[{label}] {text:?} → {} visible quads:", visible.len());
        common::print(&primitives);

        let right = visible
            .iter()
            .map(|p| p.pos().x + p.size().x)
            .fold(0.0_f32, f32::max);
        println!(
            "  right edge {right:.1} px = {:.2} cells",
            right / common::CELL_W
        );
    }
}
