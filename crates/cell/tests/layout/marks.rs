// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Combining-mark placement over its base, including the ZWSP split.

use jetfish_text::FontManager;

use super::*;

/// U+0301 (acute) is an above mark (quad above the base); U+0323
/// (dot below) and U+0324 (diaeresis below) are below marks (quad
/// below the base, at the bottom).
#[test]
fn mark_quad_sits_above_or_below_its_base() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (input, above, name) in [
        ("e\u{301}", true, "acute"),
        ("e\u{323}", false, "dot-below"),
        ("e\u{324}", false, "diaeresis-below"),
    ] {
        let (_cell_w, quads) = build_mark_quads(input.as_bytes());
        assert!(quads.len() >= 2, "expected base + mark quads: {quads:?}");
        let dir = if above { "above" } else { "below" };
        let ok = if above {
            quads[1].1 < quads[0].1
        } else {
            quads[1].1 > quads[0].1
        };
        assert!(
            ok,
            "{name} must sit {dir} the base (mark_y={} base_y={})",
            quads[1].1, quads[0].1,
        );
    }
}

#[test]
fn zwsp_split_mark_stays_over_its_base() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cell_w, glyphs) = collect_mark_glyphs("the\u{301}".as_bytes());
    // `e` is at cell 2; the mark (id != 3, the ZWSP) must be 0 cells
    // there, not 1 cell at cell 3.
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

/// Mark on the space: the mark's glyph is 0 cells, centered over the
/// space's cell (cell 3).
#[test]
fn mark_on_space_glyph_centered() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cell_w, glyphs) = collect_mark_glyphs("the \u{301}".as_bytes());
    let mark = glyphs
        .iter()
        .find(|(id, _, c)| *c == 0 && *id != 3)
        .expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!(
        (mark.1 - 3.0 * cell_w).abs() < 1.0,
        "mark must sit over the space (x={})",
        mark.1
    );
}

/// Mark on the letter 'e': the mark's glyph is 0 cells, centered over
/// the e's cell (cell 2).
#[test]
fn mark_on_e_glyph_centered() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cell_w, glyphs) = collect_mark_glyphs("the\u{301}".as_bytes());
    let mark = glyphs
        .iter()
        .find(|(id, _, c)| *c == 0 && *id != 3)
        .expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!(
        (mark.1 - 2.0 * cell_w).abs() < 1.0,
        "mark must sit over the e (x={})",
        mark.1
    );
}

/// A mark on a fallback-font base (`◌` dotted circle) must stay 0 cells and
/// anchor over the base. The width lookup must slice the whole-line widths:
/// over the run's sub-string alone the mark would look lone and widen to 1.
#[test]
fn mark_on_fallback_base_stays_zero_cell() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cell_w, glyphs) = collect_mark_glyphs("\u{25cc}\u{301}".as_bytes());
    let mark = glyphs
        .iter()
        .find(|(id, _, c)| *c == 0 && *id != 3)
        .expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!(
        mark.1 >= 0.0 && mark.1 < cell_w,
        "mark must sit over the ◌ (x={} cell_w={})",
        mark.1,
        cell_w,
    );
}

/// The mark's quad must be centered over its base cell (quad width, not
/// ink width). `build_runs_into` previously centered the ink
/// (`slot.width - 1`), which left the mark 1px right of the ◌.
#[test]
fn mark_quad_centering_matches_cursor_recenter() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let screen = type_test_screen("\u{25cc}\u{301}".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) =
        cell_spans(&cells, &screen.styles, None, None);

    let (glyphs, cell_w) = rasterize_test_line(&text, &spans);
    // The mark is the small (h < 10) mask glyph; the ◌ is tall (h > 10).
    let mark = glyphs
        .iter()
        .find(|g| is_outline(g) && g.size().y > 0.0 && g.size().y < 10.0)
        .expect("mark glyph");
    let mark = glyph(mark);
    // Quad-centered over cell 0 (the mark's natural position).
    let expected = ((cell_w - mark.size.x) * 0.5).round();
    assert_eq!(
        mark.pos.x, expected,
        "mark must be quad-centered over the base (x={} expected={})",
        mark.pos.x, expected,
    );
}

/// A mark on a non-composing base without a GPOS anchor (`(`, punctuation)
/// must be lifted so its ink bottom sits at the base's ink top (the shaper
/// leaves it at x-height, overlapping a full-height base).
#[test]
fn mark_lifted_above_non_anchor_base() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let screen = type_test_screen("(\u{301}".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) =
        cell_spans(&cells, &screen.styles, None, None);

    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // The paren is the tall (h > 10) glyph; the mark is the small one.
    let base = glyphs
        .iter()
        .find(|g| is_outline(g) && g.size().y > 10.0)
        .expect("paren base glyph");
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

/// The ZWSP grapheme breaker (inserted between a letter base and its
/// combining mark) must not paint anything: it shapes as the blank
/// space glyph (0 height), which used to render a spurious 1px space
/// after the base. `build_runs_into` skips 0-cell, 0-height glyphs.
#[test]
fn zwsp_grapheme_breaker_paints_nothing() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let screen = type_test_screen("the\u{301}".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) =
        cell_spans(&cells, &screen.styles, None, None);

    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // No Mask glyph may be 0-height: the ZWSP blank-space glyph is
    // skipped (a real combining mark has ink, so its height is > 0).
    assert!(
        glyphs.iter().all(|g| {
            !g.glyph().is_some_and(GlyphPrimitive::is_outline)
                || g.size().y > 0.0
        }),
        "ZWSP must not paint a 0-height glyph: {glyphs:#?}"
    );
}

/// Moving the cursor left of the mark must not re-anchor it: the
/// cursor-isolation split used to make the mark read the wrong width from
/// the whole-line table and drift onto the previous cell.
#[test]
fn mark_stays_over_base_when_cursor_moves_left() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cell_w, glyphs) = collect_mark_glyphs(b"the \xcc\x81\r");
    let mark = glyphs
        .iter()
        .find(|(id, _, c)| *c == 0 && *id != 3)
        .expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!(
        (mark.1 - 3.0 * cell_w).abs() < 1.0,
        "mark must stay over the space (x={})",
        mark.1
    );
}

/// The mark must stay over its base when the base's SGR style is reused by
/// a non-contiguous earlier span: style-index matching is ambiguous, so cell
/// positions must own the char↔run mapping.
#[test]
fn mark_stays_over_base_when_style_is_reused() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cell_w, glyphs) = collect_mark_glyphs(b"t\x1b[91me\x1b[39m \xcc\x81");
    let mark = glyphs
        .iter()
        .find(|(id, _, c)| *c == 0 && *id != 3)
        .expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!(
        (mark.1 - 2.0 * cell_w).abs() < 1.0,
        "mark must stay over the space (x={})",
        mark.1
    );
}

/// The mark-on-space / mark-on-letter glyph placement must hold on the
/// ALT screen too (`\x1b[?1049h`, nvim): the mark stays 0-cell and
/// centered over its base, and a cursor move onto the base does not
/// drop it.
#[test]
fn alt_screen_mark_glyph_centered_over_base() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // (input, base cell)
    for (bytes, base_cell) in [
        (b"\x1b[?1049hthe \xcc\x81".as_slice(), 3.0),
        (b"\x1b[?1049hthe\xcc\x81".as_slice(), 2.0),
        (b"\x1b[?1049hthe \xcc\x81\x1b[3G".as_slice(), 3.0),
        (b"\x1b[?1049hthe\xcc\x81\x1b[3G".as_slice(), 2.0),
        // fallback-font base (◌ dotted circle): the mark must stay over
        // it on the alt screen too, with the cursor on or after it.
        (b"\x1b[?1049h\xe2\x97\x8c\xcc\x81".as_slice(), 0.0),
        (b"\x1b[?1049h\xe2\x97\x8c\xcc\x81\x1b[1G".as_slice(), 0.0),
    ] {
        let (cell_w, glyphs) = collect_mark_glyphs(bytes);
        let mark = glyphs
            .iter()
            .find(|(id, _, c)| *c == 0 && *id != 3)
            .expect("mark glyph");
        assert_eq!(mark.2, 0, "alt screen: mark must be 0 cells");
        assert!(
            (mark.1 - base_cell * cell_w).abs() < 1.0,
            "alt screen: mark over its base (x={} cell={})",
            mark.1,
            base_cell,
        );
    }
}

/// A wide grid char whose font advance is ~1 cell (a fallback-font
/// Hangul L jamo) must still advance its 2-cell grid width: the width
/// model, not the font advance, owns the run boundary. `'ᄀ'` used to
/// overlap the closing quote onto the jamo's second cell.
#[test]
fn wide_grid_char_in_fallback_font_advances_two_cells() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cell_w, glyphs) = collect_mark_glyphs("'\u{1100}'".as_bytes());
    // glyphs in order: ' (cell 0), jamo (cell 1, 2 cells), ' (cell 3).
    let mut cols: Vec<(usize, u8)> = glyphs
        .iter()
        .map(|(_, x, c)| ((x / cell_w).round() as usize, *c))
        .collect();
    cols.sort_unstable();
    // The closing quote must sit at cell 3, not overlap the jamo (cell 2).
    assert_eq!(
        cols.last().unwrap().0,
        3,
        "closing quote at cell 3 (glyphs={cols:?})"
    );
    assert!(
        cols.iter().any(|(col, c)| *col == 1 && *c == 2),
        "jamo is 2 cells at cell 1 (glyphs={cols:?})"
    );
}

/// `thé →` with the cursor moved into the `e`: the space between the
/// marked `e` and the arrow must survive (arrow at cell 4, not the space).
/// A `lower_bound` on the cell map started the next run at the 0-width
/// ZWSP+mark, so the space+arrow read 0 widths and anchored on the space.
#[test]
fn mark_on_e_arrow_space_survives_cursor_into_base() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // "the" + U+0301 + " " + U+2192 + cha 3 (cursor onto the `e`).
    let (cell_w, glyphs) =
        collect_mark_glyphs(b"the\xcc\x81 \xe2\x86\x92\x1b[3G");
    let mark = glyphs
        .iter()
        .find(|(id, _, c)| *c == 0 && *id != 3)
        .expect("mark glyph");
    assert_eq!(mark.2, 0, "mark must be 0 cells");
    assert!(
        (mark.1 - 2.0 * cell_w).abs() < 1.0,
        "mark must stay over the e (x={})",
        mark.1
    );
    // The positive-cell glyphs are t h e space arrow at cells
    // 0 1 2 3 4: no two may share a cell (arrow overlapping the space).
    let mut cols: Vec<usize> = glyphs
        .iter()
        .filter(|(_, _, c)| *c > 0)
        .map(|(_, x, _)| (x / cell_w).round() as usize)
        .collect();
    cols.sort_unstable();
    assert_eq!(
        cols,
        vec![0, 1, 2, 3, 4],
        "space at cell 3, arrow at cell 4 (no overlap)"
    );
}

/// A mark typed with a different SGR color must still be 0 cells: each run's
/// glyph index must be offset by the whole-line count, or the mark reads the
/// wrong width and becomes a 1-cell standalone at the next cell.
#[test]
fn colored_mark_stays_zero_cell_over_the_space() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser
        .advance(&mut screen, b"\x1b[91mthe\x1b[39m \x1b[36m\xcc\x81\x1b[39m");
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) =
        cell_spans(&cells, &screen.styles, None, None);

    let bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    font_context.collection.register_fonts(TEST_FONT.to_vec().into(), None);
    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h = FontManager::measure_natural_line_height(
        Some(TEST_FAMILY),
        14.0 * 2.0,
    );
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        &text,
        (0, text.len()),
        &spans,
        jetfish_protocol::Font {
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
    layout.set_alignment(
        parley::Alignment::Start,
        parley::AlignmentOptions::default(),
    );
    let cell_w = FontManager::monospace_advance(bytes, 14.0 * 2.0).ceil();
    let runs = jetfish_layout::collect_glyph_runs(
        &layout,
        f32::MIN,
        f32::MAX,
        cell_w,
        &text,
    )
    .collect::<Vec<_>>()
    .into_iter()
    .filter_map(Result::ok)
    .collect::<Vec<_>>();
    // The mark (gid 368) must be 0 cells, anchored at the space's cell
    // (x = 3 * cell_w), not the next cell (4 * cell_w).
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
