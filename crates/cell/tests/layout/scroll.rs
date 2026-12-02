// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Viewport anchoring: sub-cell scroll, margins, and short prompts.

use jetfish_text::Raster;

use super::*;

/// Regression: a 2-line prompt (short content + blank padding below) must stay
/// top-anchored. The padding's space cells emitted empty-ink glyph quads,
/// dragging `text_bottom` to the grid bottom, so `compute_y_shift` treated the
/// prompt as bottom-anchored and it jumped per row step during a height drag.
#[test]
fn short_prompt_stays_top_anchored_across_heights() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    state.reserve_lines(2000);

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 25),
        glam::Vec2::new(cw, cell_h),
        true,
    );

    // Starship-style 2-line prompt redraw.
    let mut p = vtty::Parser::new();
    p.advance(&mut ct.0.state, b"\x1b]133;A;click_events=1\x1b\\\x1b[J");
    p.advance(
        &mut ct.0.state,
        b"\x1b[1;36mjetfish\x1b[0m on \x1b[1;35mHEAD\x1b[0m",
    );
    p.advance(&mut ct.0.state, b"\r\n");
    p.advance(&mut ct.0.state, b"\x1b[1;38;2;64;160;43m\xce\xbb\x1b[0m ");
    p.advance(&mut ct.0.state, b"\x1b]133;B\x1b\\\x1b[J\r\x1b[2C");
    ct.0.state.flush();

    // Render at several heights and record the text glyphs' (non-Solid)
    // min-Y / max-Y. A top-anchored prompt must be identical at every
    // height: no bottom-anchor glue.
    let mut reference: Option<(f32, f32)> = None;
    for h in [604, 670, 740, 808, 876, 944, 1012] {
        let rows_new = (h as f32 / cell_h).floor().max(1.0) as usize;
        ct.0.state.set_rows(rows_new);
        let (glyphs, _) = ct.layout(1360.0, 0.0, h as f32).unwrap();
        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for g in glyphs.iter() {
            if !is_solid(g) {
                min_y = min_y.min(g.pos().y);
                max_y = max_y.max(g.pos().y + g.size().y);
            }
        }
        match reference {
            None => reference = Some((min_y, max_y)),
            Some((rmin, rmax)) => {
                assert_eq!(
                    (min_y, max_y),
                    (rmin, rmax),
                    "prompt text moved at h={h} (rows={rows_new})",
                );
            }
        }
    }
}

/// A sub-cell scroll (`frac > 0`) leaves the space above the viewport empty
/// the previous line is not partially rendered (no sliver at y=-cell_h).
#[test]
fn sub_cell_scroll_keeps_the_previous_line_hidden() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..20 {
        parser.advance(&mut state, format!("L{i:02} abc\n").as_bytes());
    }
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    // Warm the atlas.
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain();

    let text_min_y = |glyphs: &[Primitive]| {
        glyphs
            .iter()
            .filter(|g| !is_solid(g))
            .map(|g| g.pos().y)
            .fold(f32::MAX, f32::min)
    };

    // Whole-cell scroll: no extra line above, min y stays >= 0 (ink sits
    // inside the top cell row). Layout + drain + re-layout so the
    // scrolled-into-view line is rasterized.
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, cell_h, cell_h + 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain();
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let (glyphs, _) = ct.layout(width, cell_h, cell_h + 5.0 * cell_h).unwrap();
    assert!(
        text_min_y(&glyphs) >= 0.0,
        "whole-cell scroll must not render a line above y=0"
    );

    // Sub-cell scroll: the previous line is not rendered above, the sub-cell
    // gap stays empty.
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let _ = ct
        .layout(width, cell_h + cell_h * 0.5, cell_h + 5.0 * cell_h)
        .unwrap();
    let _ = Raster::shared().drain();
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let (glyphs, _) = ct
        .layout(width, cell_h + cell_h * 0.5, cell_h + 5.0 * cell_h)
        .unwrap();
    let min_y = text_min_y(&glyphs);
    assert!(
        min_y >= -0.5,
        "sub-cell scroll must keep the previous line hidden (no sliver above), got {min_y}"
    );
}

/// A viewport height that is not a whole multiple of the cell height leaves
/// a bottom margin. For a scrolled viewport the next line's top sliver is
/// rendered at y = rows*`cell_h` so the margin fills smoothly instead of the
/// line popping in at the row boundary.
#[test]
fn bottom_margin_keeps_the_next_line_hidden() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..20 {
        parser.advance(&mut state, format!("L{i:02} abc\n").as_bytes());
    }
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    // Warm the atlas.
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain();

    let text_max_bottom = |glyphs: &[Primitive]| {
        glyphs
            .iter()
            .filter(|g| !is_solid(g))
            .map(|g| g.pos().y + g.size().y)
            .fold(f32::MIN, f32::max)
    };

    // Whole-cell viewport (bottom margin = 0): the next line is not
    // rendered: text stays within the 5-row grid.
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let _ = ct
        .layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.0 * cell_h)
        .unwrap();
    let _ = Raster::shared().drain();
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let (glyphs, _) = ct
        .layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.0 * cell_h)
        .unwrap();
    assert!(
        text_max_bottom(&glyphs) <= 5.0 * cell_h + 0.5,
        "whole-cell viewport must not render the next line below the grid"
    );

    // Half-cell bottom margin: the next line is not rendered, the margin stays
    // empty.
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let _ = ct
        .layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.5 * cell_h)
        .unwrap();
    let _ = Raster::shared().drain();
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let (glyphs, _) = ct
        .layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.5 * cell_h)
        .unwrap();
    let max_bottom = text_max_bottom(&glyphs);
    assert!(
        max_bottom <= 5.0 * cell_h + 0.5,
        "bottom margin must keep the next line hidden (no sliver below), got {max_bottom}"
    );
}

/// At the very bottom (`scroll_y` = 0), the bottom-anchor glue puts the
/// leftover margin above the grid. The margin stays empty: the previous
/// line is never partially rendered above y=0.
#[test]
fn bottom_anchor_margin_keeps_the_previous_line_hidden() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..20 {
        parser.advance(&mut state, format!("L{i:02} abc\n").as_bytes());
    }
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    // Warm the atlas.
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain();

    let text_min_y = |glyphs: &[Primitive]| {
        glyphs
            .iter()
            .filter(|g| !is_solid(g))
            .map(|g| g.pos().y)
            .fold(f32::MAX, f32::min)
    };

    // Whole-cell viewport (margin = 0) at the bottom: nothing above the
    // grid: min y stays >= 0.
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain();
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let (glyphs, _) = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    assert!(
        text_min_y(&glyphs) >= -0.5,
        "whole-cell viewport at the bottom must not render above y=0"
    );

    // Half-cell margin at the bottom: the previous line is not rendered:
    // the margin stays empty (no partial line above the grid).
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, 0.0, 5.5 * cell_h).unwrap();
    let _ = Raster::shared().drain();
    ct.0.extend.layout_gen = ct.0.extend.layout_gen.wrapping_add(1);
    let (glyphs, _) = ct.layout(width, 0.0, 5.5 * cell_h).unwrap();
    let min_y = text_min_y(&glyphs);
    assert!(
        min_y >= -0.5,
        "bottom-anchor margin must keep the previous line hidden (no sliver above), got {min_y}"
    );
}
