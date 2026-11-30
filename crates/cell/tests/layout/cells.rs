//! Cell placement in the layout: clipping on shrink, wide glyphs, cursor snapping.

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
    let Some((cw, cell_h)) = test_font() else { return };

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
    let max_x =
        glyphs.iter().map(|g| g.pos().x + g.size().x).fold(0.0_f32, f32::max);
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
    let Some((cw, cell_h)) = test_font() else { return };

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
    let max_x =
        glyphs.iter().map(|g| g.pos().x + g.size().x).fold(0.0_f32, f32::max);
    assert!(
        max_x <= 40.0 * cw + cw * 0.5,
        "a wide lead at the clipped boundary must not overhang, got max_x={max_x}"
    );
}

/// The cursor cannot sit on a wide glyph's second cell: a 2-cell ZWJ
/// family (`x👨‍👩y`) with the cursor moved onto the woman's cell must draw
/// the block over the whole family from its leading cell, not one cell
/// right (which shifted the block onto the neighbour `y`).
#[test]
fn cursor_on_wide_second_cell_snaps_to_glyph_start() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else { return };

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
    let cursor = glyphs.iter().find(|g| {
        is_solid(g) && g.size().y >= cell_h - 1.0 && g.size().x > cw
    });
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
    let Some((cw, cell_h)) = test_font() else { return };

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
        .find(|g| {
            is_outline(g)
                && g.pos().y > 20.0
                && g.pos().y < 40.0
                && g.size().y > 20.0
        })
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
    let Some((cw, cell_h)) = test_font() else { return };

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
    let Some((cw, cell_h)) = test_font() else { return };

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
    let Some((cw, cell_h)) = test_font() else { return };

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

/// Adjacent block-element rows must tile seamlessly: a `▌` on row N and
/// row N+1 touch (no gap, no overlap). The block fill is anchored to the
/// cell top, not the glyph's ink top: a fallback glyph's ink top sits
/// above the line, which left a gap at the cell bottom.
#[test]
fn adjacent_block_fills_tile_seamlessly() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else { return };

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
    let Some((cw, cell_h)) = test_font() else { return };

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

/// The blurred (unfocused) block cursor is a hollow outline: four thin
/// solid edges, no fill, no text inversion.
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
    assert_eq!(glyphs[0].pos(), glam::Vec2::new(17.0, 0.0), "top edge origin");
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
    let d_fg = jetfish_protocol::base16::DEFAULT_FG;
    let d_bg = jetfish_protocol::base16::DEFAULT_BG;
    assert!(
        cell_bg_rect(&s, &cells[0], &s.styles, 0, 0.0, 10.0, 16.0, d_fg, d_bg)
            .is_none(),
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
        cell_bg_rect(
            &s2, &cells2[0], &s2.styles, 0, 0.0, 10.0, 16.0, d_fg, d_bg,
        )
        .is_some(),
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
