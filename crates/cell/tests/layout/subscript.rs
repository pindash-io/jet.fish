// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Superscripts and Subscripts (U+2070..U+209F): one cell per char, and a
//! glyph for every char — the reported `ₙ` (U+2099) drop.

use jetfish_text::Raster;

use super::*;

/// Every superscript/subscript char is a single-cell char and must shape a
/// glyph; none may be dropped. The subscript small `n` `ₙ` (U+2099) is the
/// reported case.
#[test]
fn superscripts_and_subscripts_shape_one_glyph_each() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // T, subscript 1, T, subscript 2, T, subscript n, T, superscript n.
    parser.advance(&mut state, "T\u{2081}T\u{2082}T\u{2099}T\u{207F}\n".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    let GlyphBatch { glyphs, .. } = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();

    let text_glyphs: Vec<_> = glyphs.iter().filter(|g| g.glyph().is_some()).collect();
    assert_eq!(text_glyphs.len(), 8, "T₁ T₂ Tₙ Tⁿ must produce 8 glyphs, one per char");

    // Each glyph sits in its own cell, left to right, no gaps.
    let mut cols: Vec<u32> = text_glyphs.iter().map(|g| g.glyph().unwrap().cell_col).collect();
    cols.sort_unstable();
    assert_eq!(cols, vec![0, 1, 2, 3, 4, 5, 6, 7], "one glyph per consecutive cell");
}

/// `ₙ` (U+2099) is not in the default mono, Menlo, so it falls back to the
/// system UI font, whose glyph is narrower than a cell. The cell grid is
/// still one cell per char: the fallback glyph must advance a full cell so
/// the cursor, the selection, and the following text stay on the grid, not
/// hug the narrower ink.
#[test]
fn subscript_n_fallback_advances_one_full_cell() {
    let _g = atlas_guard();
    let Some(menlo) = jetfish_text::FontManager::font_data("Menlo") else {
        return;
    };
    let cw = jetfish_text::FontManager::monospace_advance(menlo.as_ref(), 14.0 * 2.0).ceil();

    let text = "\u{2099}x";
    let mut font_context = jetfish_text::FontManager::shared().context();
    let layout_cx = Raster::shared().layout_context();
    let mut layout_cx = layout_cx.lock().unwrap();
    let mut layout = parley::Layout::default();
    let cell_h = jetfish_text::FontManager::measure_natural_line_height(None, 14.0 * 2.0);
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        text,
        (0, text.len()),
        &Spans::new(),
        jetfish_geometry::Font { size: 14.0, scale_factor: 2.0, ..Default::default() },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &Palette::default(),
        None,
        &[],
        true,
    );
    layout.break_all_lines(None);
    let glyphs: Vec<_> = jetfish_layout::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cw, text)
        .filter_map(Result::ok)
        .flat_map(|r| r.glyphs().to_vec())
        .collect();

    assert_eq!(glyphs.len(), 2, "ₙx must shape one glyph per char");
    // The fallback ₙ fills its cell, not its narrower proportional ink.
    let sub = glyphs[0];
    assert!(
        (sub.packed_end - sub.render_x - cw).abs() <= 0.5,
        "the fallback ₙ must advance one cell ({cw}), got {}",
        sub.packed_end - sub.render_x,
    );
    // The following `x` sits on the next cell boundary.
    let x = glyphs[1];
    assert!((x.render_x - cw).abs() <= 0.5, "`x` must sit at cell 1 ({cw}), got {}", x.render_x,);
}
