// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Which face each run resolves to, and the quads it produces.
//!
//! A run whose face has no cmap entry for the char is the `.notdef` box.
//!
//! Run: `cargo run -p jetfish_layout --example tofu -- '➜'`

mod common;

use parley::layout::PositionedLayoutItem;

fn main() {
    let text = std::env::args().nth(1).unwrap_or_else(|| "➜".to_owned());
    let layout = common::layout(&text, &common::Line::DEFAULT);

    let mut seen = std::collections::BTreeSet::new();
    for item in layout.lines().flat_map(|line| line.items()) {
        let PositionedLayoutItem::GlyphRun(run) = item else {
            continue;
        };
        let font = run.run().font();
        let family = common::face_names(font.data.data(), font.index)
            .map(|(family, _)| family)
            .unwrap_or_else(|| "?".to_owned());
        let id = run.positioned_glyphs().next().map(|glyph| glyph.id);
        if seen.insert(format!("{family}#{id:?}")) {
            println!("parley run family={family:?} glyph_id={id:?}");
        }
    }

    common::print(&common::render(&text, &common::Line::DEFAULT));
}
