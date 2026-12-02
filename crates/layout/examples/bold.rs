// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Whether a `FontWeight::new(700)` request reaches the family's Bold face
//! rather than a synthesized embolden.
//!
//! Run: `cargo run -p jetfish_layout --example bold`

mod common;

use parley::layout::PositionedLayoutItem;

fn main() {
    for (label, weight) in [("regular", 400.0), ("bold", 700.0)] {
        let line = common::Line {
            weight,
            ..common::Line::DEFAULT
        };
        let layout = common::layout("hello", &line);
        let face = layout
            .lines()
            .flat_map(|line| line.items())
            .find_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    let font = run.run().font();
                    common::face_names(font.data.data(), font.index)
                }
                PositionedLayoutItem::InlineBox(_) => None,
            });
        match face {
            Some((family, subfamily)) => {
                println!("{label:8} weight={weight}: {family} / {subfamily}");
            }
            None => println!("{label:8} weight={weight}: no glyph run"),
        }
    }
}
