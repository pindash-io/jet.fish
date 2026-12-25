// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Combining-mark placement over its base, including the ZWSP split.

use jetfish_text::FontManager;

use super::*;

/// Acute is an above mark; dot-below and diaeresis-below sit at the bottom.
#[test]
fn mark_quad_sits_above_or_below_its_base() {
    let _g = atlas_guard();
    for (input, above, name) in [
        ("e\u{301}", true, "acute"),
        ("e\u{323}", false, "dot-below"),
        ("e\u{324}", false, "diaeresis-below"),
    ] {
        let (_cell_w, quads) = build_mark_quads(input.as_bytes());
        assert!(quads.len() >= 2, "expected base + mark quads: {quads:?}");
        let dir = if above { "above" } else { "below" };
        let ok = if above { quads[1].1 < quads[0].1 } else { quads[1].1 > quads[0].1 };
        assert!(ok, "{name} must sit {dir} the base (mark_y={} base_y={})", quads[1].1, quads[0].1,);
    }
}

#[test]
fn zwsp_split_mark_stays_over_its_base() {
    let _g = atlas_guard();
    let (cell_w, glyphs) = collect_mark_glyphs("the\u{301}".as_bytes());
    // The mark is 0 cells over the `e` at cell 2, not 1 cell at cell 3.
    let mark = glyphs
        .iter()
        .find(|(id, _, c)| *c == 0 && *id != 3)
        .expect("mark glyph must be 0 cells over `e`");
    assert!(
        (mark.1 - 2.0 * cell_w).abs() < 1.0,
        "mark must sit over the `e` (x={}, cell_w={cell_w})",
        mark.1
    );
}

/// A mark on a space is 0 cells, centered over the space's cell.
#[test]
fn mark_on_space_glyph_centered() {
    let _g = atlas_guard();
    let (cell_w, glyphs) = collect_mark_glyphs("the \u{301}".as_bytes());
    let mark = glyphs.iter().find(|(id, _, c)| *c == 0 && *id != 3).expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!((mark.1 - 3.0 * cell_w).abs() < 1.0, "mark must sit over the space (x={})", mark.1);
}

/// A mark on a letter is 0 cells, centered over the letter's cell.
#[test]
fn mark_on_e_glyph_centered() {
    let _g = atlas_guard();
    let (cell_w, glyphs) = collect_mark_glyphs("the\u{301}".as_bytes());
    let mark = glyphs.iter().find(|(id, _, c)| *c == 0 && *id != 3).expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!((mark.1 - 2.0 * cell_w).abs() < 1.0, "mark must sit over the e (x={})", mark.1);
}

/// A mark on a fallback base (`◌`) stays 0 cells, anchored over the base.
#[test]
fn mark_on_fallback_base_stays_zero_cell() {
    let _g = atlas_guard();
    let (cell_w, glyphs) = collect_mark_glyphs("\u{25cc}\u{301}".as_bytes());
    let mark = glyphs.iter().find(|(id, _, c)| *c == 0 && *id != 3).expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!(
        mark.1 >= 0.0 && mark.1 < cell_w,
        "mark must sit over the ◌ (x={} cell_w={})",
        mark.1,
        cell_w,
    );
}

/// The mark quad centers over its base cell by quad width, not ink width.
#[test]
fn mark_quad_centering_matches_cursor_recenter() {
    let _g = atlas_guard();
    let screen = type_test_screen("\u{25cc}\u{301}".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);

    let (glyphs, cell_w) = rasterize_test_line(&text, &spans);
    // The mark is the only zero-cell glyph.
    let mark = glyphs
        .iter()
        .find(|g| is_outline(g) && g.size().y > 0.0 && g.glyph().is_some_and(|gl| gl.cells == 0))
        .expect("mark glyph");
    let mark = glyph(mark);
    // Quad-centered over cell 0.
    let expected = ((cell_w - mark.size.x) * 0.5).round();
    assert_eq!(
        mark.pos.x, expected,
        "mark must be quad-centered over the base (x={} expected={})",
        mark.pos.x, expected,
    );
}

/// A mark on a non-composing base (`(`) lifts to the base's ink top.
#[test]
fn mark_lifted_above_non_anchor_base() {
    let _g = atlas_guard();
    let screen = type_test_screen("(\u{301}".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);

    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // The paren is the tall, h > 10 glyph; the mark is the small one.
    let base =
        glyphs.iter().find(|g| is_outline(g) && g.size().y > 10.0).expect("paren base glyph");
    let mark = glyphs
        .iter()
        .find(|g| is_outline(g) && g.size().y > 0.0 && g.size().y < 10.0)
        .expect("mark glyph");
    assert!(
        mark.pos().y + mark.size().y <= base.pos().y + 1.0,
        "mark must sit above the paren (mark bottom {} > base top {})",
        mark.pos().y + mark.size().y,
        base.pos().y,
    );
}

/// The ZWSP breaker paints nothing (blank, 0 height); no spurious space.
#[test]
fn zwsp_grapheme_breaker_paints_nothing() {
    let _g = atlas_guard();
    let screen = type_test_screen("the\u{301}".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);

    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // No mask glyph is 0-height: the ZWSP blank is skipped, marks have ink.
    assert!(
        glyphs
            .iter()
            .all(|g| { !g.glyph().is_some_and(GlyphPrimitive::is_outline) || g.size().y > 0.0 }),
        "ZWSP must not paint a 0-height glyph: {glyphs:#?}"
    );
}

/// Moving the cursor left of the mark must not re-anchor it.
#[test]
fn mark_stays_over_base_when_cursor_moves_left() {
    let _g = atlas_guard();
    let (cell_w, glyphs) = collect_mark_glyphs(b"the \xcc\x81\r");
    let mark = glyphs.iter().find(|(id, _, c)| *c == 0 && *id != 3).expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!((mark.1 - 3.0 * cell_w).abs() < 1.0, "mark must stay over the space (x={})", mark.1);
}

/// The mark stays over its base even when an earlier span reuses its `SGR`.
#[test]
fn mark_stays_over_base_when_style_is_reused() {
    let _g = atlas_guard();
    let (cell_w, glyphs) = collect_mark_glyphs(b"t\x1b[91me\x1b[39m \xcc\x81");
    let mark = glyphs.iter().find(|(id, _, c)| *c == 0 && *id != 3).expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!((mark.1 - 2.0 * cell_w).abs() < 1.0, "mark must stay over the space (x={})", mark.1);
}

/// Mark placement holds on the alt screen too: 0 cells, centered over the base.
#[test]
fn alt_screen_mark_glyph_centered_over_base() {
    let _g = atlas_guard();
    // input, base cell
    for (bytes, base_cell) in [
        (b"\x1b[?1049hthe \xcc\x81".as_slice(), 3.0),
        (b"\x1b[?1049hthe\xcc\x81".as_slice(), 2.0),
        (b"\x1b[?1049hthe \xcc\x81\x1b[3G".as_slice(), 3.0),
        (b"\x1b[?1049hthe\xcc\x81\x1b[3G".as_slice(), 2.0),
        // The mark stays over the fallback `◌` on the alt screen too.
        (b"\x1b[?1049h\xe2\x97\x8c\xcc\x81".as_slice(), 0.0),
        (b"\x1b[?1049h\xe2\x97\x8c\xcc\x81\x1b[1G".as_slice(), 0.0),
    ] {
        let (cell_w, glyphs) = collect_mark_glyphs(bytes);
        let mark = glyphs.iter().find(|(id, _, c)| *c == 0 && *id != 3).expect("mark glyph");
        assert_eq!(mark.2, 0, "alt screen: mark must be 0 cells");
        assert!(
            (mark.1 - base_cell * cell_w).abs() < 1.0,
            "alt screen: mark over its base (x={} cell={})",
            mark.1,
            base_cell,
        );
    }
}

/// A wide Hangul jamo keeps its 2-cell grid width despite a 1-cell advance.
#[test]
fn wide_grid_char_in_fallback_font_advances_two_cells() {
    let _g = atlas_guard();
    let (cell_w, glyphs) = collect_mark_glyphs("'\u{1100}'".as_bytes());
    // glyphs in order: ', cell 0, jamo, cell 1, 2 cells, ', cell 3.
    let mut cols: Vec<(usize, u8)> =
        glyphs.iter().map(|(_, x, c)| ((x / cell_w).round() as usize, *c)).collect();
    cols.sort_unstable();
    // The closing quote must sit at cell 3, not overlap the jamo, cell 2.
    assert_eq!(cols.last().unwrap().0, 3, "closing quote at cell 3 (glyphs={cols:?})");
    assert!(
        cols.iter().any(|(col, c)| *col == 1 && *c == 2),
        "jamo is 2 cells at cell 1 (glyphs={cols:?})"
    );
}

/// With the cursor moved into the `e`, the space + arrow after it survive.
#[test]
fn mark_on_e_arrow_space_survives_cursor_into_base() {
    let _g = atlas_guard();
    // "the" + U+0301 + " " + U+2192 + cha 3, cursor onto the `e`.
    let (cell_w, glyphs) = collect_mark_glyphs(b"the\xcc\x81 \xe2\x86\x92\x1b[3G");
    let mark = glyphs.iter().find(|(id, _, c)| *c == 0 && *id != 3).expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!((mark.1 - 2.0 * cell_w).abs() < 1.0, "mark must stay over the e (x={})", mark.1);
    // The glyphs t h e space arrow sit at cells 0-4; none overlap.
    let mut cols: Vec<usize> = glyphs
        .iter()
        .filter(|(_, _, c)| *c > 0)
        .map(|(_, x, _)| (x / cell_w).round() as usize)
        .collect();
    cols.sort_unstable();
    assert_eq!(cols, vec![0, 1, 2, 3, 4], "space at cell 3, arrow at cell 4 (no overlap)");
}

/// A mark with a different `SGR` color is still 0 cells.
#[test]
fn colored_mark_stays_zero_cell_over_the_space() {
    let _g = atlas_guard();
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, b"\x1b[91mthe\x1b[39m \x1b[36m\xcc\x81\x1b[39m");
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);

    let bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    register_test_font();
    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h = FontManager::measure_natural_line_height(Some(TEST_FAMILY), 14.0 * 2.0);
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        &text,
        (0, text.len()),
        &spans,
        jetfish_geometry::Font {
            size: 14.0,
            scale_factor: 2.0,
            family: Some(TEST_FAMILY.into()),
            ..Default::default()
        },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &Palette::default(),
        None,
        &[],
        true,
    );
    layout.break_all_lines(Some(400.0));
    layout.set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
    let cell_w = FontManager::monospace_advance(bytes, 14.0 * 2.0).ceil();
    let runs = jetfish_layout::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, &text)
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    // The mark is 0 cells, anchored at the space's cell, not the next.
    for r in &runs {
        for g in r.glyphs() {
            let (id, x, cells) = (g.id, g.pos.x, g.cells);
            if cells == 0 && id != 3 {
                assert_eq!(cells, 0, "colored mark must be 0 cells");
                assert!(
                    (x - 3.0 * cell_w).abs() < 1.0,
                    "colored mark must sit over the space (x={x})"
                );
            }
        }
    }
}
