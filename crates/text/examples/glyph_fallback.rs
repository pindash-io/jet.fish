// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Which face in the terminal stack resolves a char, and whether it covers it.
//!
//! The stack falls through primary mono, the emoji family, the symbol family
//! (macOS only), generic mono, and math. A run whose face has no cmap entry for
//! the char renders as tofu, so the two facts are reported together.
//!
//! Run: `cargo run -p jetfish_text --example glyph_fallback -- 𝔹`

mod common;

use parley::layout::PositionedLayoutItem;

fn main() {
    let text = std::env::args().nth(1).unwrap_or_else(|| "𝔹".to_owned());
    let char = text.chars().next().unwrap_or('𝔹');
    let layout = common::layout(&text, &common::Line::DEFAULT);

    let mut seen = std::collections::BTreeSet::new();
    for item in layout.lines().flat_map(|line| line.items()) {
        let PositionedLayoutItem::GlyphRun(run) = item else {
            continue;
        };
        let font = run.run().font();
        let key = (font.data.data().as_ptr() as usize, font.index);
        if !seen.insert(key) {
            continue;
        }
        let Some((family, subfamily)) =
            common::face_names(font.data.data(), font.index)
        else {
            println!("(unreadable font data)");
            continue;
        };
        let glyph = run.positioned_glyphs().next().map(|glyph| glyph.id);
        let covered = common::covers(font.data.data(), font.index, char);
        println!(
            "face {family} / {subfamily} first_glyph={glyph:?} covers {char:?} = {covered}"
        );
    }
}
