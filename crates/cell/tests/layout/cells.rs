// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell placement in the layout.
//!
//! Clipping on shrink, wide glyphs, cursor snapping.

use jetfish_text::FontManager;

use super::*;

/// Splitting a full-screen TUI (alt screen) keeps the old line content
/// (`set_cols_alt` does not reflow), so the layout must clip the stale cells
/// past the new grid width, otherwise they render into the neighbour pane
/// (the inner-right afterimage).
#[test]
fn alt_screen_shrink_clips_glyphs_to_the_new_width() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, &b"X".repeat(80));
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 25),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    // Halve the width: the alt screen keeps the 80-cell line, but the layout
    // must not emit glyphs past the 40-cell grid.
    ct.resize(glam::Vec2::new(40.0 * cw, 25.0 * cell_h));
    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    let max_x = glyphs
        .iter()
        .map(|g| g.pos().x + g.size().x)
        .fold(0.0_f32, f32::max);
    assert!(
        max_x <= 41.0 * cw,
        "alt shrink must clip glyphs to the new width, got max_x={max_x}"
    );
}

/// A wide glyph whose lead lands on the clipped right boundary keeps its
/// lead but loses its trailer to the truncate: the 2-cell lead must not
/// overhang one cell into the neighbour pane (the afterimage).
#[test]
fn alt_screen_shrink_clips_a_wide_glyph_at_the_boundary() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // 39 narrow cells, then a 2-cell wide glyph (its lead at col 39), then
    // trailing content: shrinking to 40 keeps the lead but drops the trailer.
    let line = format!("{}あ{}", "X".repeat(39), "X".repeat(39));
    parser.advance(&mut state, line.as_bytes());
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 25),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    ct.resize(glam::Vec2::new(40.0 * cw, 25.0 * cell_h));
    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    let max_x = glyphs
        .iter()
        .map(|g| g.pos().x + g.size().x)
        .fold(0.0_f32, f32::max);
    assert!(
        max_x <= 40.0 * cw + cw * 0.5,
        "a wide lead at the clipped boundary must not overhang, got max_x={max_x}"
    );
}

/// The cursor cannot sit on a wide glyph's second cell.
///
/// A 2-cell ZWJ family (`x👨‍👩y`) with the cursor moved onto the woman's cell
/// must draw the block over the whole family from its leading cell, not one
/// cell right (which shifted the block onto the neighbour `y`).
#[test]
fn cursor_on_wide_second_cell_snaps_to_glyph_start() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    // `x` + family (2 cells) + `y`, then cub 2 → cursor on the family's
    // second cell (the woman), which must snap back to the leading cell.
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "x👨\u{200d}👩y".as_bytes());
    parser.advance(&mut state, b"\x1b[2D");
    state.flush();
    assert_eq!(state.cursor_col(), 2, "cursor sits on the second cell");

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    // The cursor block is the full-height solid. It must start at the
    // family's leading cell (col 1), spanning 2 cells, not at col 2.
    let cursor = glyphs
        .iter()
        .find(|g| is_solid(g) && g.size().y >= cell_h - 1.0 && g.size().x > cw);
    let Some(cursor) = cursor else {
        panic!("no full-height wide cursor solid found: {glyphs:?}");
    };
    assert!(
        (cursor.pos().x - cw).abs() <= 1.0,
        "cursor block must snap to the family's leading cell (col 1 = {cw}px), got x={}",
        cursor.pos().x,
    );
    assert!(
        (cursor.size().x - 2.0 * cw).abs() <= 1.0,
        "cursor block must span the whole 2-cell family, got width={}",
        cursor.size().x,
    );
}

/// nvim's indent guide: a bare `│` (U+2502) after a cursor move with no SGR,
/// so it inherits the pen:
///
/// ```text
/// \x1b[?2026h\x1b[A\x1b[A│\x1b[15;8H│\x1b[13;8H\x1b[?2026l
/// \x1b[?2026h\n\n\n\n│\x1b[17;8H\x1b[?2026l
/// ```
///
/// The row-below `│` overhangs its row top by ~1px, and `invert_cursor_cell`
/// classified by ink top, so it was read as the cursor row: recolored and
/// re-centered.
#[test]
fn nvim_indent_bar_after_cursor_move_survives_focused_cursor() {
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
    // Alt screen (nvim `?1049h`), then the indent gray pen, a `│` on row
    // 1 col 3, and the cursor moved up to row 0 col 3 (the row above).
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b"\x1b[2;4H\x1b[38;2;111;110;105m\xe2\x94\x82");
    parser.advance(&mut state, b"\x1b[1;4H");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    // The indent `│` is the Mask glyph on row 1 (its ink overhangs the
    // row top, so pos.y ≈ 33 with a 34px cell).
    let bar = glyphs
        .iter()
        .find(|g| is_outline(g) && g.pos().y > 20.0 && g.pos().y < 40.0 && g.size().y > 20.0)
        .expect("indent │ mask glyph on row 1 must exist");

    // Gray ink (111;110;105), not the inverted behind/text color.
    assert_eq!(
        glyph(bar).color,
        0x6F6E_69FF,
        "indent │ must keep its gray pen color"
    );
    // No per-glyph background (inversion would set bg_color).
    assert_eq!(
        glyph(bar).bg_color,
        0,
        "indent │ must not carry a per-glyph bg (not inverted)"
    );
    // Not re-centered by the cursor block: the glyph stays at its natural
    // cell position (col 3 starts at x=51, glyph centered at 58 for a
    // 4px-wide box glyph within a 17px cell).
    assert!(
        (bar.pos().x - 58.0).abs() < 2.0,
        "indent │ must not be re-centered, got x={}",
        bar.pos().x
    );
}

/// A solid block element (`█`) drawn with no SGR must take the resolved
/// foreground (the theme's default fg), not the run's style brush: the
/// brush is the default black when no SGR fg is set, which made a `█` in
/// the alt screen invisible on a dark background.
#[test]
fn alt_screen_block_fill_uses_resolved_fg() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let expected_fg = vtty::u32_to_rgba(state.shared.theme.defaults.fg);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // A full block with no SGR: the run brush is black, the resolved fg
    // is the theme's default.
    parser.advance(&mut state, "\u{2588}".as_bytes());
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    let block = glyphs
        .iter()
        .find(|g| is_solid(g))
        .expect("█ must render as a solid block fill");
    assert!(
        path(block).color == vtty::rgba_to_u32(expected_fg),
        "█ block fill must use the resolved default fg, got {:#010X} want {:#010X}",
        path(block).color,
        vtty::rgba_to_u32(expected_fg)
    );
}

/// The fzf/zi pointer `▌` (U+258C, left half block) must fill exactly the
/// cell grid: width `cell_w/2`, height `cell_h`, not parley's natural line
/// height. The fallback glyph's ascent/descent overflow used to bleed it
/// into the next row.
#[test]
fn fzf_thumb_block_fill_matches_cell_grid() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // fzf's alt-screen selected-row pointer: `▌` with the red pointer
    // color (the `pointer:red` theme color).
    parser.advance(
        &mut state,
        b"\x1b[?1049h\x1b[38;2;175;48;41m\xE2\x96\x8C\x1b[0m",
    );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    let block = glyphs
        .iter()
        .find(|g| is_solid(g) && g.size().x < cw)
        .expect("▌ must render as a solid block fill");
    assert!(
        (block.size().y - cell_h).abs() < 0.01,
        "▌ block fill height must equal the cell grid ({cell_h}), got {}",
        block.size().y
    );
    assert!(
        (block.size().x - cw / 2.0).abs() < 0.01,
        "▌ (left half block) width must be half the cell ({}), got {}",
        cw / 2.0,
        block.size().x
    );
    assert_eq!(
        path(block).color,
        0xaf30_29ff,
        "▌ block fill must use the resolved pointer color"
    );
}

/// The fzf/zi `▌` pointer must draw on top of the selected row's light
/// background rect (both are page-0 solid fills). The old `glyphs.extend
/// (bgs)` merge order painted the background over the pointer, hiding the
/// yellow indicator entirely.
#[test]
fn fzf_thumb_pointer_draws_over_background() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // The selected item's `▌`: gold (208,162,21) on the light selected-row
    // background (242,240,229).
    parser.advance(
        &mut state,
        b"\x1b[?1049h\x1b[;1;38;2;208;162;21;48;2;242;240;229m\xE2\x96\x8C\x1b[0m",
    );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    // The pointer fill (narrow solid) must come after the cell background
    // rect (wide solid) in the page-0 draw order.
    let pointer = glyphs
        .iter()
        .position(|g| is_solid(g) && g.size().x < cw)
        .expect("▌ pointer solid must be present");
    let background = glyphs
        .iter()
        .position(|g| is_solid(g) && g.size().x >= cw)
        .expect("selected-row background solid must be present");
    assert!(
        pointer > background,
        "▌ pointer (index {pointer}) must draw over the background (index {background})"
    );
}

/// Adjacent block-element rows must tile seamlessly.
///
/// A `▌` on row N and row N+1 touch (no gap, no overlap). The block fill is
/// anchored to the cell top, not the glyph's ink top: a fallback glyph's ink
/// top sits above the line, which left a gap at the cell bottom.
#[test]
fn adjacent_block_fills_tile_seamlessly() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(3);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(
            &mut state,
            b"\x1b[?1049h\x1b[1;1H\x1b[38;2;208;162;21m\xE2\x96\x8C\x1b[2;1H\x1b[38;2;208;162;21m\xE2\x96\x8C\x1b[0m",
        );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 3),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    let mut thumbs: Vec<_> = glyphs
        .iter()
        .filter(|g| is_solid(g) && g.size().x < cw)
        .map(|g| (g.pos().y, g.size().y))
        .collect();
    thumbs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    assert_eq!(thumbs.len(), 2, "two `▌` blocks expected");
    let (top0, h0) = thumbs[0];
    let (top1, _h1) = thumbs[1];
    assert!((h0 - cell_h).abs() < 0.01, "block height must equal cell_h");
    assert!(
        (top1 - (top0 + h0)).abs() < 0.01,
        "adjacent blocks must touch: row0 bottom={} row1 top={top1}",
        top0 + h0
    );
}

/// The MAIN screen (no `?1049h`) gets the same block-fill geometry as the
/// alt screen: a `▌` on a coloured background fills its cell (height =
/// `cell_h`) and draws over the background rect (the z-order fix must not
/// be alt-specific).
#[test]
fn main_screen_block_fill_over_background() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // MAIN screen (no alt): gold `▌` on a blue background.
    parser.advance(
        &mut state,
        b"\x1b[48;2;0;100;200m\x1b[38;2;208;162;21m\xE2\x96\x8C\x1b[0m",
    );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 1),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    // The pointer fill (narrow) must come after the background rect
    // (wide) and fill the cell height.
    let pointer = glyphs
        .iter()
        .position(|g| is_solid(g) && g.size().x < cw)
        .expect("▌ pointer solid must be present");
    let background = glyphs
        .iter()
        .position(|g| is_solid(g) && g.size().x >= cw)
        .expect("background solid must be present");
    assert!(
        pointer > background,
        "main-screen `▌` must draw over the background"
    );
    assert!(
        (glyphs[pointer].size().y - cell_h).abs() < 0.01,
        "main-screen `▌` height must equal cell_h, got {}",
        glyphs[pointer].size().y
    );
}

/// The blurred (unfocused) block cursor is a hollow outline.
///
/// Four thin solid edges, no fill, no text inversion.
#[test]
fn block_cursor_outline_draws_four_edges() {
    let fg = [1.0, 0.0, 0.0, 1.0];
    let glyphs = block_cursor_outline(17.0, 0.0, 17.0, 34.0, fg);
    assert_eq!(glyphs.len(), 4, "four edges");
    assert!(
        glyphs.iter().all(|g| { is_solid(g) }),
        "all edges are solid rects"
    );
    let t = jetfish_engine::tuning::CURSOR_HOLLOW_BORDER_WIDTH as f32;
    // top (17,0,17,t)  bottom (17,34-t,17,t)  left (17,0,t,34)  right (34-t,0,t,34)
    assert_eq!(
        glyphs[0].pos(),
        glam::Vec2::new(17.0, 0.0),
        "top edge origin"
    );
    assert_eq!(glyphs[0].size(), glam::Vec2::new(17.0, t));
    assert_eq!(
        glyphs[1].pos(),
        glam::Vec2::new(17.0, 34.0 - t),
        "bottom edge origin"
    );
    assert_eq!(glyphs[2].size(), glam::Vec2::new(t, 34.0));
    assert_eq!(
        glyphs[3].pos(),
        glam::Vec2::new(17.0 + 17.0 - t, 0.0),
        "right edge origin"
    );
}

#[test]
fn cell_bg_rect_only_for_non_default_bg() {
    // A default cell returns None (the shader falls back to the global
    // bg); the wxmzozzz destructure swap made `bg` hold the foreground
    // and every cell emitted a bg quad.
    let mut s = CellScreen::new(Grid::new(10, 0));
    s.set_rows(1);
    let mut p = vtty::Parser::new();
    p.advance(&mut s, b"a");
    s.flush();
    let cells = s.visible_cells_at(0);
    let d_fg = jetfish_color::base16::DEFAULT_FG;
    let d_bg = jetfish_color::base16::DEFAULT_BG;
    assert!(
        cell_bg_rect(&s, &cells[0], &s.styles, 0, 0.0, 10.0, 16.0, d_fg, d_bg).is_none(),
        "default-bg cell emits no bg rect"
    );
    // A non-default SGR bg returns exactly one rect.
    let mut s2 = CellScreen::new(Grid::new(10, 0));
    s2.set_rows(1);
    let mut p2 = vtty::Parser::new();
    p2.advance(&mut s2, b"\x1b[48;5;1mb");
    s2.flush();
    let cells2 = s2.visible_cells_at(0);
    assert!(
        cell_bg_rect(&s2, &cells2[0], &s2.styles, 0, 0.0, 10.0, 16.0, d_fg, d_bg,).is_some(),
        "non-default-bg cell emits one bg rect"
    );
}

#[test]
fn cell_decoration_quads_draw_underline_and_strike() {
    // A single underline cell draws one thin underline quad.
    let q = cell_decoration_quads(
        0.0,
        0.0,
        10.0,
        16.0,
        1.0,
        [1.0, 1.0, 1.0, 1.0],
        SgrFlags::UNDERLINE,
        UnderlineStyle::Single,
        None,
    );
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].pos().y, 15.0); // base = cell_h - decor_t
    // Double underline draws two quads.
    let q = cell_decoration_quads(
        0.0,
        0.0,
        10.0,
        16.0,
        1.0,
        [1.0, 1.0, 1.0, 1.0],
        SgrFlags::UNDERLINE,
        UnderlineStyle::Double,
        None,
    );
    assert_eq!(q.len(), 2);
    // Strikethrough draws one mid-cell quad.
    let q = cell_decoration_quads(
        0.0,
        0.0,
        10.0,
        16.0,
        1.0,
        [1.0, 1.0, 1.0, 1.0],
        SgrFlags::STRIKETHROUGH,
        UnderlineStyle::None,
        None,
    );
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].pos().y, 8.0); // cell_h * 0.5
    // No decoration flags → no quads.
    let q = cell_decoration_quads(
        0.0,
        0.0,
        10.0,
        16.0,
        1.0,
        [1.0, 1.0, 1.0, 1.0],
        SgrFlags::empty(),
        UnderlineStyle::None,
        None,
    );
    assert!(q.is_empty());
}

#[test]
fn reverse_video_space_emits_a_background_rect() {
    // The Pi TUI draws its cursor as `\x1b[7m \x1b[27m` (a reverse-video
    // space). SGR 7 must resolve the space's bg to the fg color so a solid
    // block is emitted, not a blank space.
    let mut s = CellScreen::new(Grid::new(10, 0));
    s.set_rows(1);
    let mut p = vtty::Parser::new();
    p.advance(&mut s, b"\x1b[7m \x1b[27m");
    s.flush();
    let cells = s.visible_cells_at(0);
    let d_fg = jetfish_color::base16::DEFAULT_FG;
    let d_bg = jetfish_color::base16::DEFAULT_BG;
    assert!(
        cell_bg_rect(&s, &cells[0], &s.styles, 0, 0.0, 10.0, 16.0, d_fg, d_bg).is_some(),
        "reversed space must emit a bg rect (the Pi cursor block)"
    );
}

#[test]
fn reverse_video_space_renders_a_solid_block() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[7m \x1b[27m");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(10, 1),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert!(
        !solids.is_empty(),
        "the reversed space must emit a solid bg block"
    );
}

#[test]
fn reverse_video_space_renders_a_solid_block_in_alt() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(2);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h\x1b[7m \x1b[27m");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(10, 2),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert!(
        !solids.is_empty(),
        "the alt-screen reversed space must emit a solid bg block"
    );
}

#[test]
fn hidden_cursor_does_not_cover_a_reverse_video_cell() {
    // A TUI draws its own cursor as a reverse-video char and hides the
    // hardware cursor. The hidden-cursor placeholder (default-bg) must not
    // cover that char's background block, or the char reads as a blank space.
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[7m3\x1b[27m\x1b[H\x1b[?25l");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(10, 1),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(
        solids.len(),
        1,
        "exactly one solid: the reversed char's bg block"
    );
}

#[test]
fn box_drawing_border_glyphs_are_not_blank() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(3);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // A small box-drawing table.
    parser.advance(
        &mut state,
        "\u{250c}\u{2500}\u{2500}\u{2510}\r\n\
         \u{2502}a\u{2502}\r\n\
         \u{2514}\u{2500}\u{2500}\u{2518}\r\n"
            .as_bytes(),
    );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(10, 3),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    // Four box-drawing glyphs (┌ ┐ └ ┘) plus the 'a'; ─/│ are also glyphs.
    let outline = glyphs.iter().filter(|g| is_outline(g)).count();
    assert!(
        outline >= 4,
        "box-drawing border glyphs must be rasterized, got {outline} outlines"
    );
}

#[test]
fn cursor_isolation_does_not_emit_notdef_for_box_drawing() {
    // The pi TUI's border row: box-drawing with the hardware cursor parked on
    // one of the glyphs. Cursor isolation must not produce glyph id 0 (.notdef
    // = the diamond-question-mark tofu).
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    // Every box-drawing char (the pi TUI's mixed-weight table borders).
    let all: String = (0x2500..=0x257f)
        .map(|cp| char::from_u32(cp).unwrap())
        .collect();
    parser.advance(&mut screen, all.as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);

    let font_bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    font_context
        .collection
        .register_fonts(TEST_FONT.to_vec().into(), None);
    let cell_h = FontManager::measure_natural_line_height(Some(TEST_FAMILY), 14.0 * 2.0);
    let cell_w = FontManager::monospace_advance(font_bytes, 14.0 * 2.0).ceil();

    let ncols = all.chars().count();
    for cursor_col in 0..ncols {
        let (text, spans, _) = cell_spans(&cells, &screen.styles, Some(cursor_col), None);
        let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
            parley::LayoutContext::new();
        let mut layout = parley::Layout::default();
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
        layout.set_alignment(
            parley::Alignment::Start,
            parley::AlignmentOptions::default(),
        );
        let runs = jetfish_layout::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, &text)
            .collect::<Vec<_>>();
        for run in runs.into_iter().filter_map(Result::ok) {
            for g in run.glyphs() {
                assert_ne!(
                    g.id, 0,
                    "notdef emitted at cursor col {cursor_col}: {text:?}"
                );
            }
        }
    }
}

#[test]
fn cursor_move_build_into_reshape_does_not_emit_notdef() {
    // Rebuild the SAME parley layout via build_into as the cursor moves
    // across a box-drawing border: the cached-layout reuse must not leak a
    // stale ligature-off range that shapes a glyph as .notdef.
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "┌─┐".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);

    let font_bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    font_context
        .collection
        .register_fonts(TEST_FONT.to_vec().into(), None);
    let cell_h = FontManager::measure_natural_line_height(Some(TEST_FAMILY), 14.0 * 2.0);
    let cell_w = FontManager::monospace_advance(font_bytes, 14.0 * 2.0).ceil();
    let font = jetfish_geometry::Font {
        size: 14.0,
        scale_factor: 2.0,
        family: Some(TEST_FAMILY.into()),
        ..Default::default()
    };

    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    for cursor_col in 0..3 {
        let (text, spans, cursor_range) =
            cell_spans(&cells, &screen.styles, Some(cursor_col), None);
        jetfish_layout::build_line_layout(
            &mut layout,
            &mut font_context,
            &mut layout_cx,
            &text,
            (0, text.len()),
            &spans,
            font.clone(),
            cell_h,
            [1.0; 4],
            [0.0; 4],
            &Palette::default(),
            cursor_range,
            &[],
            true,
        );
        layout.break_all_lines(Some(400.0));
        layout.set_alignment(
            parley::Alignment::Start,
            parley::AlignmentOptions::default(),
        );
        let runs = jetfish_layout::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, &text)
            .collect::<Vec<_>>();
        for run in runs.into_iter().filter_map(Result::ok) {
            for g in run.glyphs() {
                assert_ne!(
                    g.id, 0,
                    "notdef after build_into reshape at cursor {cursor_col}"
                );
            }
        }
    }
}
