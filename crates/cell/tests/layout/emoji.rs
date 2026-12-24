// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Wide, 2-cell emoji: backspace, centering, and the text that follows.

use super::*;

/// Backspace deletes a wide emoji in one press, it is one character, two cells,
/// not one cell at a time.
#[test]
fn backspace_deletes_wide_emoji_in_one() {
    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "x😀".as_bytes());
    state.flush();
    assert_eq!(state.cursor_col(), 3, "cursor after x😀 is at cell 3");
    parser.advance(&mut state, b"\x7f");
    state.flush();
    assert_eq!(state.cursor_col(), 1, "one backspace deletes the whole emoji, not one cell");
    assert_eq!(state.line_text(0), "x  ", "the emoji is gone");
}

/// A wide emoji centers in its two cells and the following text lands on the
/// next cell, no overlap.
#[test]
fn wide_emoji_centers_and_text_follows() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "x😀y".as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(20, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 20.0 * cw);
    let mut xs: Vec<(u32, f32, f32)> =
        glyphs.iter().filter_map(|p| p.glyph()).map(|g| (g.cell_col, g.pos.x, g.size.x)).collect();
    xs.sort_by_key(|g| g.0);
    // x at cell 0, emoji at cell 1, 2 cells, y at cell 3.
    assert_eq!(xs[0].0, 0, "x at cell 0");
    assert_eq!(xs[1].0, 1, "emoji at cell 1");
    assert_eq!(xs[2].0, 3, "y at cell 3, after the 2-cell emoji");
    let emoji_right = xs[1].1 + xs[1].2;
    let y_left = xs[2].1;
    assert!(
        y_left >= emoji_right - 1.0,
        "y must not overlap the emoji (emoji right={emoji_right}, y={y_left})"
    );
}

/// A lone skin-tone modifier is its own 2-cell swatch: it centers like a
/// wide emoji and the following text lands on the next cell, no overlap.
#[test]
fn lone_skin_tone_centers_and_text_follows() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "x🏻y".as_bytes());
    state.flush();
    assert_eq!(state.cursor_col(), 4, "x + 🏻(2) + y");
    let mut ct = test_term(state, U16Vec2::new(20, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 20.0 * cw);
    let mut xs: Vec<(u32, f32, f32)> =
        glyphs.iter().filter_map(|p| p.glyph()).map(|g| (g.cell_col, g.pos.x, g.size.x)).collect();
    xs.sort_by_key(|g| g.0);
    assert_eq!(xs[0].0, 0, "x at cell 0");
    assert_eq!(xs[1].0, 1, "lone 🏻 at cell 1");
    assert_eq!(xs[2].0, 3, "y at cell 3, after the 2-cell swatch");
    let swatch_right = xs[1].1 + xs[1].2;
    let y_left = xs[2].1;
    assert!(
        y_left >= swatch_right - 1.0,
        "y must not overlap the 🏻 (swatch right={swatch_right}, y={y_left})"
    );
    // The lone skin tone resolves to the Apple Color Emoji bitmap, not the
    // outline fallback, the ZWSP split keeps it out of the `x` grapheme.
    let swatch_kind =
        glyphs.iter().filter_map(|p| p.glyph()).find(|g| g.cell_col == 1).map(|g| g.kind);
    assert_eq!(swatch_kind, Some(jetfish_primitive::GlyphKind::Bitmap), "🏻 is the color bitmap");
}

/// Same centering through the alt-screen path, Pi/Tmux/Herdr.
#[test]
fn wide_emoji_centers_and_text_follows_in_alt() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, "x😀y".as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(20, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 20.0 * cw);
    let mut xs: Vec<(u32, f32, f32)> =
        glyphs.iter().filter_map(|p| p.glyph()).map(|g| (g.cell_col, g.pos.x, g.size.x)).collect();
    xs.sort_by_key(|g| g.0);
    assert_eq!(xs[0].0, 0, "x at cell 0");
    assert_eq!(xs[1].0, 1, "emoji at cell 1");
    assert_eq!(xs[2].0, 3, "y at cell 3");
    let emoji_right = xs[1].1 + xs[1].2;
    let y_left = xs[2].1;
    assert!(
        y_left >= emoji_right - 1.0,
        "y must not overlap the emoji (emoji right={emoji_right}, y={y_left})"
    );
}

/// After deleting the char after a wide emoji, the block cursor stays after
/// the emoji, on the next cell, not at the emoji's leading cell.
#[test]
fn cursor_after_deleting_text_stays_after_emoji() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "x😀y".as_bytes());
    parser.advance(&mut state, b"\x7f");
    state.flush();
    assert_eq!(state.cursor_col(), 3, "cursor after deleting y is cell 3");
    let mut ct = test_term(state, U16Vec2::new(20, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 20.0 * cw);
    let cursor = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("block cursor solid");
    assert!(
        (path(cursor).pos.x - 3.0 * cw).abs() <= 1.0,
        "cursor must sit at cell 3 after the emoji ({}px), got x={}",
        3.0 * cw,
        path(cursor).pos.x,
    );
}

/// A fish red re-echo over a run of emoji then a backspace that drops the
/// last one must keep the remaining emoji on their 2-cell glyphs.
#[test]
fn backspace_after_red_reecho_keeps_remaining_emoji() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(40, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "> ".as_bytes());
    parser.advance(&mut state, "🐻❄️👁️🗨️\r\x1b[10C".as_bytes());
    parser.advance(&mut state, "\x1b[8D\x1b[91m🐻❄️👁️🗨️\x1b[39m\r\x1b[10C".as_bytes());
    parser.advance(&mut state, "\x08\x1b[K\r\x1b[9C".as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(40, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    let emoji: Vec<_> = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.kind == jetfish_primitive::GlyphKind::Bitmap)
        .map(|g| (g.cell_col as usize, g.size.x))
        .collect();
    assert_eq!(emoji.len(), 3, "three emoji must remain, got {emoji:?}");
    for &(_, s) in &emoji {
        assert!(s > 20.0, "remaining emoji must stay 2 cells wide, got {emoji:?}");
    }
}

/// Renders `seq` and returns the `)` glyph's `, atlas_size, pos.x`, the cell
/// right after `🐻❄️👁️🗨️`, cell 8.
fn paren_glyph(seq: &str) -> Option<(U16Vec2, f32)> {
    let _g = atlas_guard();
    let (cw, cell_h) = test_font()?;
    let mut state = CellScreen::new(Grid::new(40, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, seq.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(40, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.cell_col == 8)
        .map(|g| (g.atlas_size, g.pos.x))
}

/// Renders `seq` and returns the `(` glyph's `, atlas_size, pos.x` at the
/// cell right after `☝🏻`, cell 3.
fn skin_paren_glyph(seq: &str) -> Option<(U16Vec2, f32)> {
    let _g = atlas_guard();
    let (cw, cell_h) = test_font()?;
    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, seq.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(20, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 20.0 * cw);
    glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.cell_col == 3)
        .map(|g| (g.atlas_size, g.pos.x))
}

/// Pi's selection re-colors the skin-tone emoji with fg+bg, `SGR` 38/48. The
/// emoji must keep its 2-cell bitmap and the `(` after it must keep its
/// glyph and position, the drag-selection disappearance repro.
#[test]
fn selection_highlight_skin_tone_keeps_the_following_paren() {
    let plain = skin_paren_glyph("☝🏻 (").expect("the plain `(`");
    let highlighted = skin_paren_glyph("\x1b[0;38;2;255;252;240;48;2;184;70;132m☝🏻\x1b[0m (")
        .expect("the highlighted `(`");
    assert_eq!(highlighted, plain, "selection highlight must keep the `(` glyph");
}

/// A flag followed by a lone regional indicator keeps both glyphs: the flag
/// bitmap plus the isolated `RI`. The 3-`RI` sequence must not drop to zero, and
/// the isolated `RI` must stay a natural outline glyph, its own `font_info` kind,
/// not inherit the flag's emoji scale from the run lead.
#[test]
fn flag_plus_lone_regional_indicator_renders_both() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "🇮🇳🇺".as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(10, 1), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let count = glyphs.iter().filter(|p| p.glyph().is_some()).count();
    assert_eq!(count, 2, "flag + lone RI must render both glyphs");
    // The isolated `RI` is the only outline glyph; it keeps its natural 25×23
    // ink instead of the emoji scale the flag lead would impose.
    let outline = glyphs
        .iter()
        .filter_map(|p| match p {
            Primitive::Glyph(g) if g.kind == jetfish_primitive::GlyphKind::Outline => Some(g),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(outline.len(), 1, "exactly one outline glyph (the lone RI)");
    assert_eq!(outline[0].cells, 2, "the lone RI keeps its 2-cell grid width");
    assert_eq!(
        outline[0].size,
        glam::Vec2::new(25.0, 23.0),
        "the lone RI keeps its natural outline size, not the flag's emoji scale"
    );
}

/// A lone regional indicator between ASCII keeps its 2-cell width in the grid.
#[test]
fn lone_regional_indicator_between_ascii_keeps_two_cells() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "a🇮b".as_bytes());
    state.flush();
    assert_eq!(
        state.cursor_col(),
        4,
        "a(1) + 🇮(2) + b(1) = 4 cells, got col {}",
        state.cursor_col()
    );
    let mut ct = test_term(state, U16Vec2::new(10, 1), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 10.0 * cw);
    let count = glyphs.iter().filter(|p| p.glyph().is_some()).count();
    assert_eq!(count, 3, "a, lone RI, b must all render");
}
/// A skin-tone emoji, `☝🏻` spans two cells and the following `(` lands on
/// the cell after it: the lone-modifier width fix must not push the paren
/// under the emoji.
#[test]
fn skin_tone_emoji_centers_and_paren_follows() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "☝🏻 (".as_bytes());
    state.flush();
    assert_eq!(state.cursor_col(), 4, "☝🏻(2) + space(1) + ((1)");
    let mut ct = test_term(state, U16Vec2::new(20, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 20.0 * cw);
    let emoji = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.kind == jetfish_primitive::GlyphKind::Bitmap)
        .expect("☝🏻 is the color bitmap");
    assert_eq!(emoji.cell_col, 0, "☝🏻 at cell 0");
    assert_eq!(emoji.cells, 2, "☝🏻 spans 2 cells");
    let paren =
        glyphs.iter().filter_map(|p| p.glyph()).find(|g| g.cell_col == 3).expect("the ( at cell 3");
    let emoji_right = emoji.pos.x + emoji.size.x;
    assert!(
        paren.pos.x >= emoji_right - 1.0,
        "( must not overlap ☝🏻 (emoji right={emoji_right}, (={})",
        paren.pos.x
    );
}

/// A color-only change (fg, fg+bg selection, reverse-video, or a middle
/// emoji) must not re-shape the `)` that follows the emoji run.
#[test]
fn color_only_changes_keep_the_following_glyph() {
    let plain = paren_glyph("🐻❄️👁️🗨️) tail").expect("the plain `)`");
    for (what, seq) in [
        ("fg-only", "🐻❄️👁️\x1b[38;2;255;252;240m🗨️\x1b[39m) tail"),
        ("selection highlight", "🐻❄️👁️\x1b[0;38;2;255;252;240;48;2;184;70;132m🗨️\x1b[0m) tail"),
        ("reverse-video", "🐻❄️👁️\x1b[7m🗨️\x1b[27m) tail"),
        ("middle emoji", "🐻❄️\x1b[38;2;255;252;240m👁️\x1b[39m🗨️) tail"),
    ] {
        let styled = paren_glyph(seq).expect("the styled `)`");
        assert_eq!(styled, plain, "{what} change must keep the `)` glyph");
    }
}
