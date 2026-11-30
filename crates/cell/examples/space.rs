// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Spaces produce a quad with no ink: parley positions one per space, the
//! rasterizer emits nothing for it, and the quad's size is zero. Prints the
//! quad count beside the count that has ink.
//!
//! Run: `cargo run -p jetfish_cell --example space`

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

    for text in [" ", "  ", "a ", " a"] {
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
            None,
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
        let inked = glyphs
            .iter()
            .filter(|p| p.size().x > 0.0 && p.size().y > 0.0)
            .count();
        println!("{text:?} -> {} quads, {inked} with ink", glyphs.len());
    }
}
