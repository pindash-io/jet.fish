// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe parley line metrics for the terminal monospace font across a few
//! font sizes, so the cell-size vs parley line-height relationship (the
//! source of 1px vertical hairlines between cell-background rects) can be
//! inspected without launching the window.
//!
//! Run: `cargo run -p jetfish_layout --example probe`

use parley::{Alignment, AlignmentOptions, FontFamily, StyleProperty};

use jetfish_text::{ColorBrush, FontManager, Raster};

fn main() {
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    let font_bytes = FontManager::mono_font(None).unwrap().blob;
    let layout_cx = Raster::shared().layout_context();
    let mut layout_cx = layout_cx.lock().unwrap();

    let families = FontManager::default_font_families();

    for fs in [13.0_f32, 14.0, 16.0] {
        let cw = FontManager::monospace_advance(font_bytes.as_ref(), fs * 2.0);
        let ch = (fs * 1.2).max(1.0) * 2.0;
        eprintln!(
            "fs={fs} cw={cw:.4} ch={ch:.4} ceil_cw={} ceil_ch={}",
            cw.ceil(),
            ch.ceil()
        );

        let ff = FontFamily::from(families.as_slice());
        let text = "g"; // single line, typical glyph with a descender
        let mut b =
            layout_cx.ranged_builder(&mut font_context, text, 2.0, true);
        b.push_default(ff);
        b.push_default(StyleProperty::FontSize(fs));
        b.push_default(StyleProperty::LineHeight(
            parley::LineHeight::FontSizeRelative(1.2),
        ));
        b.push_default(StyleProperty::Brush(ColorBrush::WHITE));
        let mut layout = b.build(text);
        layout.break_all_lines(Some(2000.0));
        layout.set_alignment(Alignment::Start, AlignmentOptions::default());
        for l in layout.lines() {
            let m = l.metrics();
            eprintln!(
                "  line_height={:.4} block_min={:.4} block_max={:.4} size={:.4} baseline={:.4} inline_min={:.4} inline_max={:.4}",
                m.line_height,
                m.block_min_coord,
                m.block_max_coord,
                m.size(),
                m.baseline,
                m.inline_min_coord,
                m.inline_max_coord
            );
        }

        // Two lines: how parley accumulates block_min_coord / line_height.
        let ff = FontFamily::from(families.as_slice());
        let text2 = "g\nh";
        let mut b =
            layout_cx.ranged_builder(&mut font_context, text2, 2.0, true);
        b.push_default(ff);
        b.push_default(StyleProperty::FontSize(fs));
        b.push_default(StyleProperty::LineHeight(
            parley::LineHeight::FontSizeRelative(1.2),
        ));
        b.push_default(StyleProperty::Brush(ColorBrush::WHITE));
        let mut layout = b.build(text2);
        layout.break_all_lines(Some(2000.0));
        layout.set_alignment(Alignment::Start, AlignmentOptions::default());
        eprintln!("  two-line:");
        for (i, l) in layout.lines().enumerate() {
            let m = l.metrics();
            eprintln!(
                "    line{i}: block_min={:.4} block_max={:.4} line_height={:.4}",
                m.block_min_coord, m.block_max_coord, m.line_height
            );
        }
    }
}
