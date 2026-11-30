// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Compare parley `build_into` (itemize + `HarfBuzz`) across OpenType feature
//! sets, to see how much the per-glyph feature lookups cost for terminal text.
//!
//! Run: `cargo run --release -p jetfish_cell --example shape_features`

use std::time::Instant;

use parley::{FontFamily, LayoutContext, StyleProperty};

use jetfish_text::Raster;

fn shape(features: Option<&str>, n: usize) -> f64 {
    let mut font_context = jetfish_text::FontManager::shared().context();
    let layout_cx = Raster::shared().layout_context();
    let mut layout_cx = layout_cx.lock().unwrap();
    let families = jetfish_text::FontManager::default_font_families();
    let ff = FontFamily::from(families.as_slice());
    let text = "src/cell_term/layout_0123.rs 100% 12345 3.3MB/s 00:00";

    let build = |font_context: &mut _, layout_cx: &mut LayoutContext<_>| {
        let mut b = layout_cx.ranged_builder(font_context, text, 1.0, true);
        b.push_default(ff.clone());
        if let Some(f) = features {
            b.push_default(StyleProperty::FontFeatures(
                parley::FontFeatures::Source(std::borrow::Cow::Borrowed(f)),
            ));
        }
        b.push_default(StyleProperty::FontWeight(parley::FontWeight::new(
            400.0,
        )));
        b.push_default(StyleProperty::FontSize(14.0));
        b.push_default(StyleProperty::LineHeight(
            parley::LineHeight::Absolute(16.0),
        ));
        b.push_default(StyleProperty::Brush(jetfish_text::ColorBrush::WHITE));
        let mut layout = parley::Layout::default();
        b.build_into(&mut layout, text);
        std::hint::black_box(&layout);
    };

    // warm
    for _ in 0..50 {
        build(&mut font_context, &mut layout_cx);
    }
    let t = Instant::now();
    for _ in 0..n {
        build(&mut font_context, &mut layout_cx);
    }
    t.elapsed().as_secs_f64() * 1e6 / n as f64
}

fn main() {
    let n = 3000;
    let full = shape(None, n);
    let liga_off =
        shape(Some("'liga' 0, 'calt' 0, 'clig' 0, 'dlig' 0, 'rlig' 0"), n);
    let kern_mark_off = shape(
        Some(
            "'liga' 0, 'calt' 0, 'clig' 0, 'dlig' 0, 'rlig' 0, 'kern' 0, 'mark' 0, 'mkmk' 0, 'ccmp' 0",
        ),
        n,
    );
    println!("full (default)          : {full:.1} us/line");
    println!("liga/calt/clig off      : {liga_off:.1} us/line");
    println!("+ kern/mark/mkmk/ccmp off: {kern_mark_off:.1} us/line");
}
