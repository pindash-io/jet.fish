// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use core::range::Range;
use std::sync::Mutex;

use parley::LayoutContext;

use jetfish_protocol::{Palette, Spans};
use jetfish_text::{ColorBrush, Raster};
use jetfish_text::FontManager;

use crate::rasterize_and_build_gpu_glyphs;
use super::build_line_layout;

/// Serializes tests that touch the process-wide raster queue + atlas.
static QUEUE_LOCK: Mutex<()> = Mutex::new(());

/// `...` must render as three cell-mapped periods when the cursor sits on a
/// dot, not the `period_period_period.liga` glyph: the ligature breaks the
/// cell→glyph mapping the block-cursor inversion depends on.
/// against the cursor block.
#[test]
fn cursor_breaks_dots_ligature() {
    let _g = QUEUE_LOCK.lock().unwrap();
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    let Some(font_blob) = FontManager::mono_font(None).map(|f| f.blob) else {
        eprintln!("Lilex not installed; skipping");
        return;
    };
    let mut layout_cx: LayoutContext<ColorBrush> = LayoutContext::new();
    let palette = Palette::default();

    let mut layout = parley::Layout::default();
    let spans = Spans::new();
    let cell_h = FontManager::natural_line_height(font_blob.as_ref(), 28.0);
    build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        "...",
        (0, 3),
        &spans,
        jetfish_protocol::Font {
            size: 14.0,
            scale_factor: 2.0,
            ..Default::default()
        },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &palette,
        Some(Range { start: 1, end: 2 }), // cursor on the middle dot
        &[],
        true,
    );
    layout.break_all_lines(Some(400.0));
    layout.set_alignment(
        parley::Alignment::Start,
        parley::AlignmentOptions::default(),
    );

    let cell_w =
        FontManager::monospace_advance(font_blob.as_ref(), 14.0 * 2.0).ceil();
    let res = Raster::shared().resources();
    let _ = rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        true,
        f32::MIN,
        f32::MAX,
        cell_w,
        "...",
    )
    .unwrap();
    Raster::shared().drain().unwrap();
    let (glyphs, _) = rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        false,
        f32::MIN,
        f32::MAX,
        cell_w,
        "...",
    )
    .unwrap();

    let masks: Vec<_> = glyphs
        .iter()
        .filter_map(|g| g.glyph())
        .filter(|g| g.is_outline() && g.size.y > 0.0)
        .collect();
    assert_eq!(
        masks.len(),
        3,
        "`...` must rasterize as three separate period glyphs (got {})",
        masks.len()
    );
    for g in &masks {
        assert!(
            g.size.x <= cell_w,
            "each period glyph must fit one cell (size.x={}, cell_w={cell_w})",
            g.size.x
        );
    }
}
