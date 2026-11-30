// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use glam::{U16Vec2, Vec2};

use super::*;
use jetfish_text::{GlyphKind, GlyphPrimitive};

/// An outline glyph of `size` at `pos`, the shape the cursor inverts.
fn glyph_at_pos(pos: Vec2, size: Vec2) -> Primitive {
    Primitive::Glyph(GlyphPrimitive::new(
        pos,
        size,
        0.0,
        U16Vec2::new(1, 26),
        U16Vec2::new(size.x as u16, size.y as u16),
        0xFFFF_0000,
        GlyphKind::Outline,
        0,
    ))
}

fn mark() -> Primitive {
    glyph_at_pos(Vec2::new(73.0, 4.0), Vec2::new(7.0, 6.0))
}

/// Cursor in: the mark keeps its natural position and is only recolored.
#[test]
fn cursor_in_keeps_mark_natural_y() {
    let mut glyphs = [mark()];
    invert_cursor_cell(
        &mut glyphs,
        0,
        4,
        17.0,
        34.0,
        17.0,
        [1.0; 4],
        [0.0; 4],
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().pos.y,
        4.0,
        "mark must not be vertically centered"
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().pos.x,
        73.0,
        "mark keeps its natural x (no re-centering)"
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().color,
        0xFFFF_FFFF,
        "mark is recolored to the inverted text color"
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().bg_color,
        0,
        "mark bg is behind color"
    );
}

/// Cursor moves out of the accent's cell: the glyph is untouched.
#[test]
fn cursor_out_leaves_mark_untouched() {
    let mut glyphs = [mark()];
    invert_cursor_cell(
        &mut glyphs,
        0,
        5,
        17.0,
        34.0,
        17.0,
        [1.0; 4],
        [0.0; 4],
    );
    assert_eq!(glyphs[0].glyph().unwrap().pos.x, 73.0);
    assert_eq!(glyphs[0].glyph().unwrap().pos.y, 4.0);
    assert_eq!(glyphs[0].glyph().unwrap().color, 0xFFFF_0000);
}

/// A row-1 glyph whose ink overhangs the row top must not be classified
/// as row 0 (the nvim indent-guide `│` vanishing under the cursor).
#[test]
fn row_below_overhang_is_not_cursor_row() {
    let mut glyphs =
        [glyph_at_pos(Vec2::new(58.0, 33.0), Vec2::new(4.0, 37.0))];
    invert_cursor_cell(
        &mut glyphs,
        0,
        3,
        17.0,
        34.0,
        17.0,
        [1.0; 4],
        [0.0; 4],
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().pos.x,
        58.0,
        "row-1 glyph must not re-center"
    );
    assert_eq!(glyphs[0].glyph().unwrap().pos.y, 33.0);
    assert_eq!(glyphs[0].glyph().unwrap().color, 0xFFFF_0000);
}

/// A normal glyph keeps its natural x; re-centering shifted it by its
/// bearing asymmetry.
#[test]
fn cursor_does_not_recenter_normal_glyph() {
    let mut glyphs =
        [glyph_at_pos(Vec2::new(19.0, 5.0), Vec2::new(14.0, 21.0))];
    invert_cursor_cell(
        &mut glyphs,
        0,
        1,
        17.0,
        34.0,
        17.0,
        [1.0; 4],
        [0.0; 4],
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().pos.x,
        19.0,
        "normal glyph must keep its natural x (no 0.5px jitter)"
    );
    assert_eq!(glyphs[0].glyph().unwrap().color, 0xFFFF_FFFF);
}

/// A 2-cell cursor inverts both columns of a wide glyph (a ZWJ family
/// emoji's two members at adjacent cells).
#[test]
fn wide_cursor_inverts_both_columns() {
    let mut glyphs = [
        glyph_at_pos(Vec2::new(17.4, 9.0), Vec2::new(16.1, 16.1)),
        glyph_at_pos(Vec2::new(34.4, 9.0), Vec2::new(16.1, 16.1)),
        // A neighbour at column 3 must not be inverted.
        glyph_at_pos(Vec2::new(51.0, 9.0), Vec2::new(14.0, 21.0)),
    ];
    // Cursor snapped to the family's leading cell (col 1), spanning 2
    // cells (block_w = 2 × 17).
    invert_cursor_cell(
        &mut glyphs,
        0,
        1,
        17.0,
        34.0,
        34.0,
        [1.0; 4],
        [0.0; 4],
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().color,
        0xFFFF_FFFF,
        "man must invert"
    );
    assert_eq!(
        glyphs[1].glyph().unwrap().color,
        0xFFFF_FFFF,
        "woman must invert"
    );
    assert_eq!(
        glyphs[2].glyph().unwrap().color,
        0xFFFF_0000,
        "the neighbour at col 3 must stay untouched"
    );
}

/// A color glyph (emoji) in the cursor cell must not be tinted: a color
/// glyph samples its own RGBA, so re-coloring flashes it to the cursor bg.
#[test]
fn color_glyph_is_not_tinted_by_the_cursor() {
    let mut glyphs = [Primitive::Glyph(GlyphPrimitive::new(
        Vec2::new(34.8, 2.0),
        Vec2::new(32.3, 32.3),
        0.0,
        U16Vec2::new(1, 1),
        U16Vec2::new(32, 32),
        0x101010FF,
        GlyphKind::Color,
        1,
    ))];
    invert_cursor_cell(
        &mut glyphs,
        0,
        2,
        17.0,
        34.0,
        17.0,
        [1.0; 4],
        [0.0; 4],
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().color,
        0x101010FF,
        "a color emoji under the cursor must keep its own color"
    );
    assert_eq!(glyphs[0].glyph().unwrap().bg_color, 0);
}

/// A right-column braille dot has a large left bearing: its ink origin sits in
/// the next cell, so the cursor match must use the pen (`pos.x - bearing_x`).
#[test]
fn right_column_braille_dot_is_not_inverted_by_the_neighbour_cursor() {
    let mut glyphs = [Primitive::Glyph(GlyphPrimitive::new(
        Vec2::new(10.0, 1.0),
        Vec2::new(7.0, 25.0),
        10.0,
        U16Vec2::new(1, 26),
        U16Vec2::new(7, 6),
        0xFFFF_0000,
        GlyphKind::Outline,
        0,
    ))];
    invert_cursor_cell(
        &mut glyphs,
        0,
        1,
        17.0,
        34.0,
        17.0,
        [1.0; 4],
        [0.0; 4],
    );
    assert_eq!(
        glyphs[0].glyph().unwrap().color,
        0xFFFF_0000,
        "⠸ at cell 0 must not be inverted by the cell-1 cursor"
    );
    assert_eq!(glyphs[0].glyph().unwrap().bg_color, 0);
}
