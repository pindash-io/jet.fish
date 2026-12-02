// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Selection rects and ligature breaking at the selection edges.

use super::*;

/// A selection covering part of a multi-cell ligature (`...`) must break it
/// into three cell-mapped periods: the per-cell highlight maps onto
/// individual glyphs, so a partial `...` must not stay one glyph.
#[test]
fn selection_breaks_dots_ligature() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b"...");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 12.0 * cw;

    // No selection: one ligature glyph.
    let ligature = layout_glyphs(&mut ct, width);
    let masks: Vec<_> = ligature
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(masks.len(), 1, "unselected `...` must be one ligature");

    // Select the first two dots: the selection splits at its edges, so the
    // two selected dots stay one `period_period.liga` and the lone trailing
    // dot is separate.
    ct.set_selection(
        Some(CellPoint { col: 0, line: 0 }),
        Some(CellPoint { col: 1, line: 0 }),
        false,
    );
    let selected = layout_glyphs(&mut ct, width);
    let masks: Vec<_> = selected
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(masks.len(), 2, "selecting two dots must shape `..` + `.`");
    assert!(
        masks[0].size().x > cw,
        "first glyph must be the 2-dot ligature (size.x={}, cell_w={cw})",
        masks[0].size().x
    );
    assert!(
        masks[1].size().x <= cw,
        "second glyph must be the lone dot (size.x={}, cell_w={cw})",
        masks[1].size().x
    );
}

/// The MAIN screen (shell, no alt buffer) exercises jetfish's own mouse
/// selection via `set_selection`: the same `..` + `.` split must apply.
#[test]
fn main_screen_selection_keeps_two_dots_ligated() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"...");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 12.0 * cw;

    ct.set_selection(
        Some(CellPoint { col: 0, line: 0 }),
        Some(CellPoint { col: 1, line: 0 }),
        false,
    );
    let glyphs = layout_glyphs(&mut ct, width);
    let masks: Vec<_> = glyphs
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(
        masks.len(),
        2,
        "main-screen selection of two dots must shape `..` + `.`"
    );
    assert!(
        masks[0].size().x > cw,
        "first glyph must be the 2-dot ligature"
    );
    assert!(masks[1].size().x <= cw, "second glyph must be the lone dot");
}

/// Selecting a middle cell must isolate only that cell.
///
/// The unselected dots before and after it keep their own ligatures (`..` +
/// `.` + `..`) instead of the whole rest of the line being shaped with
/// ligatures disabled.
#[test]
fn selection_keeps_unselected_ligatures_on_both_sides() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b".....");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 12.0 * cw;

    ct.set_selection(
        Some(CellPoint { col: 2, line: 0 }),
        Some(CellPoint { col: 2, line: 0 }),
        false,
    );
    let glyphs = layout_glyphs(&mut ct, width);
    let masks: Vec<_> = glyphs
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(
        masks.len(),
        3,
        "selecting the middle dot must shape `..` + `.` + `..`"
    );
    assert!(masks[0].size().x > cw, "leading dots keep their ligature");
    assert!(masks[1].size().x <= cw, "the selected dot is isolated");
    assert!(masks[2].size().x > cw, "trailing dots keep their ligature");
}

/// A partial SGR 7 inverse selection must also split `...`.
///
/// Inverse is resolved at RGB level, not the shaping span, so the ligature
/// previously stayed intact and the inverted dots vanished. Two inverted +
/// one normal dot shape as `..` + a lone period.
#[test]
fn inverse_selection_breaks_dots_ligature() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b"\x1b[7m..\x1b[27m.");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let glyphs = layout_glyphs(&mut ct, 12.0 * cw);
    let masks: Vec<_> = glyphs
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(
        masks.len(),
        2,
        "two inverse + one normal dot must shape as `..` + `.`"
    );
    assert!(
        masks[0].size().x > cw,
        "first glyph must be the 2-dot ligature"
    );
    assert!(masks[1].size().x <= cw, "second glyph must be the lone dot");
}

/// A background-color selection (tmux copy-mode highlights the selected text
/// with `\x1b[48;2;…m`, not SGR 7) must also keep the two selected dots as
/// one `period_period.liga` plus a lone period.
#[test]
fn background_color_selection_keeps_two_dots_ligated() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(
        &mut state,
        b"\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m..\x1b[m\x1b[91m.",
    );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let glyphs = layout_glyphs(&mut ct, 12.0 * cw);
    let masks: Vec<_> = glyphs
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(
        masks.len(),
        2,
        "background-highlighted two dots must shape as `..` + `.`"
    );
    assert!(
        masks[0].size().x > cw,
        "first glyph must be the 2-dot ligature"
    );
    assert!(masks[1].size().x <= cw, "second glyph must be the lone dot");
}

/// A background-color selection across a different-char ligature boundary
/// (`-`|`>`) must split the run while keeping `calt` on both sides: `--`
/// stays the arrow shaft, `>` stays the lone head.
#[test]
fn background_color_selection_splits_arrow_at_boundary() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(
        &mut state,
        b"\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m--\x1b[m\x1b[91m>",
    );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let glyphs = layout_glyphs(&mut ct, 12.0 * cw);
    let masks: Vec<_> = glyphs
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(
        masks.len(),
        2,
        "background-highlighted `--` + `>` must split into two glyphs"
    );
    assert!(
        masks[0].size().x > cw,
        "the `--` shaft keeps its calt ligature (size.x={}, cw={cw})",
        masks[0].size().x
    );
    assert!(
        masks[1].size().x <= cw,
        "the `>` head is a lone glyph (size.x={}, cw={cw})",
        masks[1].size().x
    );
}

/// The per-line shape cache must also key on inverse.
///
/// Applying SGR 7 to two of three dots after the un-inverted `...` was
/// already laid out must invalidate the cached ligature and re-shape into
/// `..` + `.`.
#[test]
fn inverse_change_invalidates_the_cached_dots_ligature() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b"...");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 12.0 * cw;

    // Cache the un-inverted ligature.
    let before = layout_glyphs(&mut ct, width);
    let masks_before: Vec<_> = before
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(masks_before.len(), 1, "un-inverted `...` is one ligature");

    // Overwrite the first two dots with SGR 7 reverse (`\r` + 2 dots).
    let mut parser = vtty::Parser::new();
    parser.advance(&mut ct.0.state, b"\r\x1b[7m..\x1b[27m");
    ct.0.state.flush();

    let after = layout_glyphs(&mut ct, width);
    let masks_after: Vec<_> = after
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(
        masks_after.len(),
        2,
        "inverse change must invalidate the cached ligature"
    );
}

#[test]
fn selection_does_not_shift_non_ligature_glyphs() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b"14:06");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 12.0 * cw;

    let mask_ys = |glyphs: &[Primitive]| -> Vec<f32> {
        glyphs
            .iter()
            .filter(|g| is_outline(g) && g.size().y > 0.0)
            .map(|g| g.pos().y)
            .collect()
    };

    let plain = layout_glyphs(&mut ct, width);
    let plain_ys = mask_ys(&plain);

    ct.set_selection(
        Some(CellPoint { col: 1, line: 0 }),
        Some(CellPoint { col: 1, line: 0 }),
        false,
    );
    let selected = layout_glyphs(&mut ct, width);
    let selected_ys = mask_ys(&selected);

    assert_eq!(
        selected_ys, plain_ys,
        "selecting `4` in `14:06` must not shift the other glyphs vertically"
    );
}

/// Selecting `---` must split the shaping run at the selection boundary while
/// keeping `calt` on both sides (no calt-off): `--->` → `---` + `>`, and
/// `---->` → `---` + `->`. Each range then shapes its own arrow ligature.
#[test]
fn selection_splits_arrow_at_the_boundary() {
    use jetfish_term::CellSpansBuilder;
    for (input, expected) in [(&b"--->"[..], &[3][..]), (&b"---->"[..], &[3][..])] {
        let screen = type_test_screen(input);
        let cells = screen.visible_cells_at(0);
        let mut b = CellSpansBuilder::default();
        // Select the three leading dashes (cols 0..=2).
        b.begin(None, Some((0, 2)));
        for (i, cell) in cells.cells.iter().enumerate() {
            b.push_cell(cell, &screen.styles, cells.combining(i));
        }
        assert_eq!(
            b.shaping_splits(),
            expected,
            "{:?} selected `---` must split once at byte 3",
            String::from_utf8_lossy(input),
        );
    }
}
