// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: the `...` ligature and the cursor-run-break fix. The cell grid cannot
//! invert a single dot of a multi-cell ligature, so `build_line_layout` breaks
//! the shaping run at the cursor cell.
//!
//! Run: `cargo run -p jetfish_cell --example dots_ligature`

use core::range::Range;

use parley::LayoutContext;

use jetfish_layout::build_line_layout;
use jetfish_protocol::{Palette, Spans};
use jetfish_layout::rasterize_and_build_gpu_glyphs;
use jetfish_text::{ColorBrush, Raster};

fn main() {
    let mut font_context = jetfish_text::FontManager::shared().context();
    let bytes = jetfish_text::FontManager::mono_font(None).unwrap().blob;
    let mut layout_cx: LayoutContext<ColorBrush> = LayoutContext::new();
    let palette = Palette::default();
    let cell_w = jetfish_text::FontManager::monospace_advance(
        bytes.as_ref(),
        14.0 * 2.0,
    )
    .ceil();

    // (label, cursor byte range on the middle dot)
    for (label, cursor) in [
        ("no cursor", None),
        ("cursor on middle dot", Some(Range { start: 1, end: 2 })),
    ] {
        let text = "...";
        let mut layout = parley::Layout::default();
        let cell_h = jetfish_text::FontManager::measure_natural_line_height(
            None,
            14.0 * 2.0,
        );
        build_line_layout(
            &mut layout,
            &mut font_context,
            &mut layout_cx,
            text,
            (0, text.len()),
            &Spans::new(),
            jetfish_protocol::Font {
                size: 14.0,
                scale_factor: 2.0,
                ..Default::default()
            },
            cell_h,
            [1.0; 4],
            [0.0; 4],
            &palette,
            cursor,
            &[],
            true,
        );
        layout.break_all_lines(Some(400.0));
        layout.set_alignment(
            parley::Alignment::Start,
            parley::AlignmentOptions::default(),
        );

        let res = Raster::shared().resources();
        let _ = rasterize_and_build_gpu_glyphs(
            &layout,
            &res,
            true,
            f32::MIN,
            f32::MAX,
            cell_w,
            text,
        )
        .unwrap();
        let _ = Raster::shared().drain();
        let (glyphs, _) = rasterize_and_build_gpu_glyphs(
            &layout,
            &res,
            false,
            f32::MIN,
            f32::MAX,
            cell_w,
            text,
        )
        .unwrap();

        println!("{label}:");
        for prim in &glyphs {
            let (pos, size) = (prim.pos(), prim.size());
            match prim.glyph() {
                Some(g) => println!(
                    "  pos=({:.1},{:.1}) size=({:.1},{:.1}) atlas=({},{},{},{}) page={} kind={:?}",
                    pos.x,
                    pos.y,
                    size.x,
                    size.y,
                    g.atlas_pos.x,
                    g.atlas_pos.y,
                    g.atlas_size.x,
                    g.atlas_size.y,
                    g.page_index,
                    g.kind
                ),
                None => println!(
                    "  pos=({:.1},{:.1}) size=({:.1},{:.1}) shape",
                    pos.x, pos.y, size.x, size.y
                ),
            }
        }
    }
}
