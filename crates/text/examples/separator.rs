// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Powerline separators (U+E0B0…) against the font's line box.
//!
//! A separator is drawn for the font's un-rounded line height, so its ink is
//! slightly taller than the rounded cell and it is scaled down to fit. These
//! numbers are the input to that decision: `ascent`/`descent` at each size and
//! the glyph's ink bounds.
//!
//! Run: `cargo run -p jetfish_text --example separator`

mod common;

use skrifa::MetadataProvider;
use skrifa::instance::{Location, Size};
use skrifa::raw::FontRef;

fn main() {
    let Some(font) = jetfish_text::FontManager::mono_font(None) else {
        println!("no mono font");
        return;
    };
    let Ok(font_ref) = FontRef::from_index(font.blob.as_ref(), font.index)
    else {
        println!("no readable font");
        return;
    };

    let location = Location::default();
    for points in [13.0_f32, 14.0, 16.0] {
        let size = Size::new(points * common::SCALE);
        let metrics = font_ref.metrics(size, &location);
        println!(
            "{}pt: {} px, ascent {:.2}, descent {:.2}, line gap {:.2}",
            points,
            points * common::SCALE,
            metrics.ascent,
            metrics.descent,
            metrics.leading,
        );
        let glyph_metrics = font_ref.glyph_metrics(size, &location);
        for c in ['\u{e0b0}', '\u{e0b1}', '\u{e0b2}', '\u{e0b3}', '\u{e0b6}'] {
            let Some(id) = font_ref.charmap().map(c) else {
                continue;
            };
            let advance = glyph_metrics.advance_width(id).unwrap_or(0.0);
            let Some(ink) = glyph_metrics.bounds(id) else {
                continue;
            };
            println!(
                "  U+{:04X} gid={id} advance={advance:.2} x=[{:.2},{:.2}] y=[{:.2},{:.2}]",
                c as u32, ink.x_min, ink.x_max, ink.y_min, ink.y_max
            );
        }
    }
}
