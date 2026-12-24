// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Width-model and shaping regressions for the "complex glyphs" checklist.

use super::*;

/// Types `text` into a fresh 1-row screen and returns the cursor column,
/// the packed cell width.
fn type_cols(text: &str) -> usize {
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, text.as_bytes());
    screen.flush();
    screen.cursor_col()
}

/// Keycap emoji, `1` + VS16 + U+20E3, is a 2-cell emoji, not a 1-cell
/// digit with a stray combining keycap.
#[test]
fn keycap_emoji_is_two_cells() {
    assert_eq!(type_cols("1\u{FE0F}\u{20E3}"), 2, "1️⃣");
    assert_eq!(type_cols("2\u{FE0F}\u{20E3}"), 2, "2️⃣");
    assert_eq!(type_cols("#\u{FE0F}\u{20E3}"), 2, "#️⃣");
}

/// Myanmar spacing marks, medial ra U+103C, vowel aa U+102C are 0 cells:
/// `မြန်မာ` packs to 3 cells, not 5.
#[test]
fn myanmar_word_packs_three_cells() {
    assert_eq!(type_cols("မြန်မာ"), 3, "မြန်မာ");
    assert_eq!(type_cols("တော်"), 1, "တော်");
    assert_eq!(type_cols("ကျွန်မ"), 3, "ကျွန်မ");
}

/// The combining enclosing circle, U+20DD is a 0-cell mark, so `a⃝` is
/// still 1 cell.
#[test]
fn enclosing_circle_is_zero_cell() {
    assert_eq!(type_cols("a\u{20DD}"), 1);
    assert_eq!(type_cols("a\u{20DD} b\u{20DD}"), 3);
}

/// The combining enclosing circle, U+20DD must be cell-sized and centered
/// over its base, not a half-size left-aligned glyph.
#[test]
fn enclosing_circle_is_cell_sized_and_centered() {
    let _g = atlas_guard();
    let (text, spans) = type_cell_spans("a\u{20DD}".as_bytes());
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    let base = glyphs.iter().find(|p| p.glyph().is_some_and(|g| g.cells > 0)).expect("base 'a'");
    let circle =
        glyphs.iter().find(|p| p.glyph().is_some_and(|g| g.cells == 0)).expect("circle mark");
    let base_cx = base.pos().x + base.size().x * 0.5;
    let circle_cx = circle.pos().x + circle.size().x * 0.5;
    assert!(
        (circle_cx - base_cx).abs() < 2.0,
        "circle center {circle_cx:.1} != base center {base_cx:.1}"
    );
    assert!(
        circle.size().y >= base.size().y * 0.7,
        "circle height {:.1} must enclose the base (height {:.1})",
        circle.size().y,
        base.size().y,
    );
}

/// Arabic RTL must shape one glyph per letter, not a single garbage glyph.
#[test]
fn arabic_rtl_shapes_all_letters() {
    let _g = atlas_guard();
    if !register_font("Geeza Pro") {
        return;
    }
    let (text, spans) = type_cell_spans("مرحبا".as_bytes());
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    let n = glyphs.iter().filter(|p| p.glyph().is_some()).count();
    assert!(n >= 5, "Arabic 'مرحبا' must shape 5 glyphs, got {n}");
}

/// Hebrew RTL must shape one glyph per letter.
#[test]
fn hebrew_rtl_shapes_all_letters() {
    let _g = atlas_guard();
    if !register_font("New Peninim MT") {
        return;
    }
    let (text, spans) = type_cell_spans("שלום".as_bytes());
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    let n = glyphs.iter().filter(|p| p.glyph().is_some()).count();
    assert!(n >= 4, "Hebrew 'שלום' must shape 4 glyphs, got {n}");
}

/// Devanagari `नमस्ते` selection must fill all 4 cells: the reverse-video
/// highlight is cell-aligned even though the conjunct's ink is narrower than
/// its 2-cell reservation, the reported red<->black gap.
#[test]
fn devanagari_namaste_has_no_trailing_gap() {
    let _g = atlas_guard();
    if !register_font("Shree Devanagari 714") {
        return;
    }
    let (cw, cell_h) = test_font().expect("test font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[7m");
    parser.advance(&mut state, "नमस्ते".as_bytes());
    parser.advance(&mut state, b"\x1b[27m");
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("the reverse-video bg rect");
    let right = path(bg).pos.x + path(bg).size.x;
    assert!(
        (right - 4.0 * cw).abs() <= 1.0,
        "नमस्ते selection must fill 4 cells, got right edge {right} (expected {})",
        4.0 * cw,
    );
}
