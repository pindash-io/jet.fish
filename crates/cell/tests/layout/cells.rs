// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell placement in the layout.
//!
//! Clipping on shrink, wide glyphs, cursor snapping.

use jetfish_text::FontManager;

use super::*;

/// On alt-screen split, the layout clips stale cells past the new width.
#[test]
fn alt_screen_shrink_clips_glyphs_to_the_new_width() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(80, 25), glam::Vec2::new(cw, cell_h), true);
    // Halve the width; no glyphs past the 40-cell grid.
    ct.resize(glam::Vec2::new(40.0 * cw, 25.0 * cell_h));
    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    let max_x = glyphs.iter().map(|g| g.pos().x + g.size().x).fold(0.0_f32, f32::max);
    assert!(max_x <= 41.0 * cw, "alt shrink must clip glyphs to the new width, got max_x={max_x}");
}

/// A wide glyph clipped at the right boundary does not overhang the pane.
#[test]
fn alt_screen_shrink_clips_a_wide_glyph_at_the_boundary() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // 39 cells + a wide glyph at col 39; shrink keeps lead, drops trailer.
    let line = format!("{}あ{}", "X".repeat(39), "X".repeat(39));
    parser.advance(&mut state, line.as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 25), glam::Vec2::new(cw, cell_h), true);
    ct.resize(glam::Vec2::new(40.0 * cw, 25.0 * cell_h));
    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    let max_x = glyphs.iter().map(|g| g.pos().x + g.size().x).fold(0.0_f32, f32::max);
    assert!(
        max_x <= 40.0 * cw + cw * 0.5,
        "a wide lead at the clipped boundary must not overhang, got max_x={max_x}"
    );
}

/// The cursor draws over a wide ZWJ family from its leading cell.
#[test]
fn cursor_on_wide_second_cell_snaps_to_glyph_start() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    // Cursor on the family's second cell snaps back to the lead.
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "x👨\u{200d}👩y".as_bytes());
    parser.advance(&mut state, b"\x1b[2D");
    state.flush();
    assert_eq!(state.cursor_col(), 2, "cursor sits on the second cell");

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    // The cursor starts at the family's leading cell, spanning 2 cells.
    let cursor =
        glyphs.iter().find(|g| is_solid(g) && g.size().y >= cell_h - 1.0 && g.size().x > cw);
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

/// A bare `│` that overhangs its row top is not read as the cursor row.
#[test]
fn nvim_indent_bar_after_cursor_move_survives_focused_cursor() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // Alt screen: the indent `│` on row 1, cursor moved to row 0.
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b"\x1b[2;4H\x1b[38;2;111;110;105m\xe2\x94\x82");
    parser.advance(&mut state, b"\x1b[1;4H");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    // The indent `│`'s ink overhangs its row top.
    let bar = glyphs
        .iter()
        .find(|g| is_outline(g) && g.pos().y > 20.0 && g.pos().y < 40.0 && g.size().y > 20.0)
        .expect("indent │ mask glyph on row 1 must exist");

    // Gray ink, 111;110;105, not the inverted behind/text color.
    assert_eq!(glyph(bar).color, 0x6f6e_69ff, "indent │ must keep its gray pen color");
    // No per-glyph background, inversion would set bg_color.
    assert_eq!(glyph(bar).bg_color, 0, "indent │ must not carry a per-glyph bg (not inverted)");
    // The glyph stays at its natural cell position, not re-centered.
    assert!(
        (bar.pos().x - 58.0).abs() < 2.0,
        "indent │ must not be re-centered, got x={}",
        bar.pos().x
    );
}

/// A `█` with no `SGR` takes the theme's default fg, not the style brush.
#[test]
fn alt_screen_block_fill_uses_resolved_fg() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let expected_fg = vtty::u32_to_rgba(state.shared.theme.defaults.fg);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // A `█` with no `SGR` resolves to the theme's default fg.
    parser.advance(&mut state, "\u{2588}".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    let block = glyphs.iter().find(|g| is_solid(g)).expect("█ must render as a solid block fill");
    assert!(
        path(block).color == vtty::rgba_to_u32(expected_fg),
        "█ block fill must use the resolved default fg, got {:#010X} want {:#010X}",
        path(block).color,
        vtty::rgba_to_u32(expected_fg)
    );
}

/// The `▌` pointer fills its cell grid (w `cell_w/2`, h `cell_h`), no bleed.
#[test]
fn fzf_thumb_block_fill_matches_cell_grid() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // fzf's `▌` pointer with the red pointer color.
    parser.advance(&mut state, b"\x1b[?1049h\x1b[38;2;175;48;41m\xE2\x96\x8C\x1b[0m");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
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
    assert_eq!(path(block).color, 0xaf30_29ff, "▌ block fill must use the resolved pointer color");
}

/// The `▌` pointer draws over the selected row's background rect.
#[test]
fn fzf_thumb_pointer_draws_over_background() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // The selected `▌`: gold on the light row background.
    parser.advance(
        &mut state,
        b"\x1b[?1049h\x1b[;1;38;2;208;162;21;48;2;242;240;229m\xE2\x96\x8C\x1b[0m",
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    // The pointer fill draws after the background rect in page-0 order.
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

/// Adjacent `▌` rows tile seamlessly, no gap or overlap.
#[test]
fn adjacent_block_fills_tile_seamlessly() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(80, 3), glam::Vec2::new(cw, cell_h), true);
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

/// The main screen gets the same block-fill z-order as the alt screen.
#[test]
fn main_screen_block_fill_over_background() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // MAIN screen, no alt: gold `▌` on a blue background.
    parser.advance(&mut state, b"\x1b[48;2;0;100;200m\x1b[38;2;208;162;21m\xE2\x96\x8C\x1b[0m");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);

    // The pointer fill draws after the background rect, full cell height.
    let pointer = glyphs
        .iter()
        .position(|g| is_solid(g) && g.size().x < cw)
        .expect("▌ pointer solid must be present");
    let background = glyphs
        .iter()
        .position(|g| is_solid(g) && g.size().x >= cw)
        .expect("background solid must be present");
    assert!(pointer > background, "main-screen `▌` must draw over the background");
    assert!(
        (glyphs[pointer].size().y - cell_h).abs() < 0.01,
        "main-screen `▌` height must equal cell_h, got {}",
        glyphs[pointer].size().y
    );
}

/// The blurred cursor is a hollow outline: four edges, no fill.
#[test]
fn block_cursor_outline_draws_four_edges() {
    let fg = [1.0, 0.0, 0.0, 1.0];
    let t = jetfish_engine::tuning::CURSOR_HOLLOW_BORDER_WIDTH as f32;
    let glyphs = block_cursor_outline(17.0, 0.0, 17.0, 34.0, t, fg);
    assert_eq!(glyphs.len(), 4, "four edges");
    assert!(glyphs.iter().all(|g| { is_solid(g) }), "all edges are solid rects");
    // top, 17,0,17,t  bottom, 17,34-t,17,t  left, 17,0,t,34  right, 34-t,0,t,34
    assert_eq!(glyphs[0].pos(), glam::Vec2::new(17.0, 0.0), "top edge origin");
    assert_eq!(glyphs[0].size(), glam::Vec2::new(17.0, t));
    assert_eq!(glyphs[1].pos(), glam::Vec2::new(17.0, 34.0 - t), "bottom edge origin");
    assert_eq!(glyphs[2].size(), glam::Vec2::new(t, 34.0));
    assert_eq!(glyphs[3].pos(), glam::Vec2::new(17.0 + 17.0 - t, 0.0), "right edge origin");
}

#[test]
fn cell_bg_rect_only_for_non_default_bg() {
    // A default cell returns `None`; the shader falls back to the global bg.
    let mut s = CellScreen::new(Grid::new(10, 0));
    s.set_rows(1);
    let mut p = vtty::Parser::new();
    p.advance(&mut s, b"a");
    s.flush();
    let cells = s.visible_cells_at(0);
    let d_fg = jetfish_color::base16::DEFAULT_FG;
    let d_bg = jetfish_color::base16::DEFAULT_BG;
    let bg = s.resolve_pair(&cells[0].attrs(&s.styles), d_fg, d_bg).bg;
    assert!(
        cell_bg_rect(bg, &cells[0], 0, 0.0, 10.0, 16.0, d_bg).is_none(),
        "default-bg cell emits no bg rect"
    );
    // A non-default `SGR` bg returns exactly one rect.
    let mut s2 = CellScreen::new(Grid::new(10, 0));
    s2.set_rows(1);
    let mut p2 = vtty::Parser::new();
    p2.advance(&mut s2, b"\x1b[48;5;1mb");
    s2.flush();
    let cells2 = s2.visible_cells_at(0);
    let bg2 = s2.resolve_pair(&cells2[0].attrs(&s2.styles), d_fg, d_bg).bg;
    assert!(
        cell_bg_rect(bg2, &cells2[0], 0, 0.0, 10.0, 16.0, d_bg).is_some(),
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
    // No decoration flags: no quads.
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
    // A reverse-video space emits a solid block, not a blank.
    let mut s = CellScreen::new(Grid::new(10, 0));
    s.set_rows(1);
    let mut p = vtty::Parser::new();
    p.advance(&mut s, b"\x1b[7m \x1b[27m");
    s.flush();
    let cells = s.visible_cells_at(0);
    let d_fg = jetfish_color::base16::DEFAULT_FG;
    let d_bg = jetfish_color::base16::DEFAULT_BG;
    let bg = s.resolve_pair(&cells[0].attrs(&s.styles), d_fg, d_bg).bg;
    assert!(
        cell_bg_rect(bg, &cells[0], 0, 0.0, 10.0, 16.0, d_bg).is_some(),
        "reversed space must emit a bg rect (the Pi cursor block)"
    );
}

#[test]
fn reverse_video_space_renders_a_solid_block() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[7m \x1b[27m");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(10, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert!(!solids.is_empty(), "the reversed space must emit a solid bg block");
}

#[test]
fn reverse_video_space_renders_a_solid_block_in_alt() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(2);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h\x1b[7m \x1b[27m");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(10, 2), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert!(!solids.is_empty(), "the alt-screen reversed space must emit a solid bg block");
}

#[test]
fn hidden_cursor_does_not_cover_a_reverse_video_cell() {
    // The hidden-cursor placeholder must not cover a TUI cursor's block.
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[7m3\x1b[27m\x1b[H\x1b[?25l");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(10, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(solids.len(), 1, "exactly one solid: the reversed char's bg block");
}

#[test]
fn box_drawing_border_glyphs_are_not_blank() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(10, 3), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    // Four box-drawing glyphs plus the 'a'.
    let outline = glyphs.iter().filter(|g| is_outline(g)).count();
    assert!(outline >= 4, "box-drawing border glyphs must be rasterized, got {outline} outlines");
}

#[test]
fn box_drawing_tee_junctions_are_outlines() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(3);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // A 3×3 border with tee junctions; no trailing CRLF, so all rows stay.
    parser.advance(
        &mut state,
        "\u{250c}\u{252c}\u{2510}\r\n\
         \u{251c}\u{253c}\u{2524}\r\n\
         \u{2514}\u{2534}\u{2518}"
            .as_bytes(),
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(10, 3), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let outline = glyphs.iter().filter(|g| is_outline(g)).count();
    assert_eq!(outline, 9, "all nine box-drawing glyphs must be outlines");
}

#[test]
fn box_drawing_tree_is_outlines() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(24, 0));
    state.set_rows(4);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // A file tree: the tees, `├` `└` `│` `─` must stay glyphs, not fill quads.
    parser.advance(
        &mut state,
        "\u{251c}\u{2500}\u{2500} src\r\n\
         \u{2502}   \u{251c}\u{2500}\u{2500} main.rs\r\n\
         \u{2502}   \u{2514}\u{2500}\u{2500} lib.rs\r\n\
         \u{2514}\u{2500}\u{2500} Cargo.toml"
            .as_bytes(),
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(24, 4), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 24.0 * cw);
    let outline = glyphs.iter().filter(|g| is_outline(g)).count();
    // 14 box-drawing chars plus 36 text/space chars, every one an outline.
    assert_eq!(outline, 50);
}

#[test]
fn cursor_isolation_does_not_emit_notdef_for_box_drawing() {
    // Cursor isolation must not produce .notdef tofu on a border glyph.
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    // Every box-drawing char, the pi TUI's mixed-weight table borders.
    let all: String = (0x2500..=0x257f).map(|cp| char::from_u32(cp).unwrap()).collect();
    parser.advance(&mut screen, all.as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);

    let font_bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    register_test_font();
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
        layout.set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
        let runs = jetfish_layout::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, &text)
            .collect::<Vec<_>>();
        for run in runs.into_iter().filter_map(Result::ok) {
            for g in run.glyphs() {
                assert_ne!(g.id, 0, "notdef emitted at cursor col {cursor_col}: {text:?}");
            }
        }
    }
}

#[test]
fn cursor_move_build_into_reshape_does_not_emit_notdef() {
    // Reusing the cached layout across the cursor must not leak .notdef.
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "┌─┐".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);

    let font_bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    register_test_font();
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
        layout.set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
        let runs = jetfish_layout::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, &text)
            .collect::<Vec<_>>();
        for run in runs.into_iter().filter_map(Result::ok) {
            for g in run.glyphs() {
                assert_ne!(g.id, 0, "notdef after build_into reshape at cursor {cursor_col}");
            }
        }
    }
}
