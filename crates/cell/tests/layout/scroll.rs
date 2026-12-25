// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Viewport anchoring: sub-cell scroll, margins, and short prompts.

use jetfish_text::Raster;

use super::*;

/// A short prompt + blank padding stays top-anchored.
#[test]
fn short_prompt_stays_top_anchored_across_heights() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    state.reserve_lines(2000);

    let mut ct = test_term(state, U16Vec2::new(80, 25), glam::Vec2::new(cw, cell_h), true);

    // Starship-style 2-line prompt redraw.
    let mut p = vtty::Parser::new();
    p.advance(&mut ct.0.state, b"\x1b]133;A;click_events=1\x1b\\\x1b[J");
    p.advance(&mut ct.0.state, b"\x1b[1;36mjetfish\x1b[0m on \x1b[1;35mHEAD\x1b[0m");
    p.advance(&mut ct.0.state, b"\r\n");
    p.advance(&mut ct.0.state, b"\x1b[1;38;2;64;160;43m\xce\xbb\x1b[0m ");
    p.advance(&mut ct.0.state, b"\x1b]133;B\x1b\\\x1b[J\r\x1b[2C");
    ct.0.state.flush();

    // A top-anchored prompt renders identically at every height.
    let mut reference: Option<(f32, f32)> = None;
    for h in [604, 670, 740, 808, 876, 944, 1012] {
        let rows_new = (h as f32 / cell_h).floor().max(1.0) as usize;
        ct.0.state.set_rows(rows_new);
        let GlyphBatch { glyphs, .. } = ct.layout(1360.0, 0.0, h as f32).unwrap();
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

/// Sub-cell scroll leaves no partial sliver of the previous line above.
#[test]
fn sub_cell_scroll_keeps_the_previous_line_hidden() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    // Warm the atlas.
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);

    let text_min_y = |glyphs: &[Primitive]| {
        glyphs.iter().filter(|g| !is_solid(g)).map(|g| g.pos().y).fold(f32::MAX, f32::min)
    };

    // Whole-cell scroll keeps min y >= 0, ink inside the top cell row.
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, cell_h, cell_h + 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let GlyphBatch { glyphs, .. } = ct.layout(width, cell_h, cell_h + 5.0 * cell_h).unwrap();
    assert!(text_min_y(&glyphs) >= 0.0, "whole-cell scroll must not render a line above y=0");

    // Sub-cell scroll: no previous line above, the gap stays empty.
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, cell_h + cell_h * 0.5, cell_h + 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let GlyphBatch { glyphs, .. } =
        ct.layout(width, cell_h + cell_h * 0.5, cell_h + 5.0 * cell_h).unwrap();
    let min_y = text_min_y(&glyphs);
    assert!(
        min_y >= -0.5,
        "sub-cell scroll must keep the previous line hidden (no sliver above), got {min_y}"
    );
}

/// A partial bottom margin fills smoothly, not popping in at the row boundary.
#[test]
fn bottom_margin_keeps_the_next_line_hidden() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    // Warm the atlas.
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);

    let text_max_bottom = |glyphs: &[Primitive]| {
        glyphs
            .iter()
            .filter(|g| !is_solid(g))
            .map(|g| g.pos().y + g.size().y)
            .fold(f32::MIN, f32::max)
    };

    // Whole-cell viewport: the next line stays within the 5-row grid.
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let GlyphBatch { glyphs, .. } =
        ct.layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.0 * cell_h).unwrap();
    assert!(
        text_max_bottom(&glyphs) <= 5.0 * cell_h + 0.5,
        "whole-cell viewport must not render the next line below the grid"
    );

    // Half-cell margin: the next line is not rendered.
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.5 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let GlyphBatch { glyphs, .. } =
        ct.layout(width, 3.0 * cell_h, 3.0 * cell_h + 5.5 * cell_h).unwrap();
    let max_bottom = text_max_bottom(&glyphs);
    assert!(
        max_bottom <= 5.0 * cell_h + 0.5,
        "bottom margin must keep the next line hidden (no sliver below), got {max_bottom}"
    );
}

/// At the bottom, the leftover margin sits empty above the grid.
#[test]
fn bottom_anchor_margin_keeps_the_previous_line_hidden() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    // Warm the atlas.
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);

    let text_min_y = |glyphs: &[Primitive]| {
        glyphs.iter().filter(|g| !is_solid(g)).map(|g| g.pos().y).fold(f32::MAX, f32::min)
    };

    // At the bottom: nothing above the grid, min y >= 0.
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let GlyphBatch { glyphs, .. } = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    assert!(
        text_min_y(&glyphs) >= -0.5,
        "whole-cell viewport at the bottom must not render above y=0"
    );

    // Half-cell margin at the bottom: no partial line above the grid.
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let _ = ct.layout(width, 0.0, 5.5 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let GlyphBatch { glyphs, .. } = ct.layout(width, 0.0, 5.5 * cell_h).unwrap();
    let min_y = text_min_y(&glyphs);
    assert!(
        min_y >= -0.5,
        "bottom-anchor margin must keep the previous line hidden (no sliver above), got {min_y}"
    );
}
