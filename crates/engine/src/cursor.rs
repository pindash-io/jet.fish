// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor rendering helpers.

use jetfish_primitive::Primitive;

/// Inverts the text glyphs in the cursor cell, both packed `0xRRGGBBAA`.
pub fn invert_cursor_cell(
    glyphs: &mut [Primitive],
    row: usize,
    col: usize,
    cell_w: f32,
    cell_h: f32,
    block_w: f32,
    fg: u32,
    bg: u32,
) {
    // The cursor block spans 1 column, or 2 over a wide glyph.
    let cells = (block_w / cell_w.max(1.0)).round().max(1.0) as isize;
    let cell_h_recip = cell_h.max(1.0).recip();
    let (row, col) = (row as isize, col as isize);

    // Glyphs are emitted base-first, then their marks, so the most recent
    // base's row is the row of the marks that follow it. A mark that overhangs
    // the row, a Khmer below-vowel, has its ink center in the next row, so its
    // row must come from its base, not its own ink.
    let mut current_base: Option<(u32, isize)> = None;
    for primitive in glyphs {
        let Some(glyph) = primitive.glyph_mut().filter(|g| g.is_outline()) else {
            continue;
        };
        // The stored cell column, not the ink origin. A braille dot's
        // bearing would round into the next cell.
        let glyph_col = glyph.cell_col as isize;
        if !(col..col + cells).contains(&glyph_col) {
            continue;
        }
        // The glyph's vertical center, not its ink top. Box-drawing glyphs
        // overhang the row top.
        let center_row = ((glyph.pos.y + glyph.size.y * 0.5) * cell_h_recip).floor() as isize;
        if glyph.cells > 0 {
            current_base = Some((glyph.cell_col, center_row));
        }
        let glyph_row = if glyph.cells == 0 {
            current_base.filter(|&(c, _)| c == glyph.cell_col).map_or(center_row, |(_, r)| r)
        } else {
            center_row
        };
        if glyph_row != row {
            continue;
        }
        // Recolor only: the glyph keeps its natural position. Re-centering
        // shifted normal glyphs by their bearing asymmetry.
        glyph.color = bg;
        glyph.bg_color = fg;
    }
}

#[cfg(test)]
mod tests {
    use glam::{U16Vec2, Vec2};
    use jetfish_primitive::{GlyphKind, GlyphPrimitive};

    use super::*;

    /// Outline glyph of `size` at `pos`, the shape the cursor inverts.
    fn glyph_at_pos(pos: Vec2, size: Vec2) -> Primitive {
        // These tests use a 17px cell; derive the column from the position,
        // the old pen had a zero bearing.
        let cell_col = (pos.x / 17.0).round() as u32;
        Primitive::Glyph(GlyphPrimitive::new(
            pos,
            size,
            cell_col,
            true,
            false,
            0.0,
            size.x,
            U16Vec2::new(1, 26),
            U16Vec2::new(size.x as u16, size.y as u16),
            0xffff_0000,
            GlyphKind::Outline,
            0,
        ))
    }

    fn mark() -> Primitive {
        glyph_at_pos(Vec2::new(73.0, 4.0), Vec2::new(7.0, 6.0))
    }

    /// The cursor is on the mark's cell.
    ///
    /// The mark keeps its natural position and is only recolored.
    #[test]
    fn cursor_in_keeps_mark_natural_y() {
        let mut glyphs = [mark()];
        invert_cursor_cell(&mut glyphs, 0, 4, 17.0, 34.0, 17.0, 0, 0xffff_ffff);
        assert_eq!(glyphs[0].glyph().unwrap().pos.y, 4.0, "mark must not be vertically centered");
        assert_eq!(
            glyphs[0].glyph().unwrap().pos.x,
            73.0,
            "mark keeps its natural x (no re-centering)"
        );
        assert_eq!(
            glyphs[0].glyph().unwrap().color,
            0xffff_ffff,
            "mark is recolored to the inverted text color"
        );
        assert_eq!(glyphs[0].glyph().unwrap().bg_color, 0, "mark bg is behind color");
    }

    /// The cursor moves out of the accent's cell. The glyph is untouched.
    #[test]
    fn cursor_out_leaves_mark_untouched() {
        let mut glyphs = [mark()];
        invert_cursor_cell(&mut glyphs, 0, 5, 17.0, 34.0, 17.0, 0, 0xffff_ffff);
        assert_eq!(glyphs[0].glyph().unwrap().pos.x, 73.0);
        assert_eq!(glyphs[0].glyph().unwrap().pos.y, 4.0);
        assert_eq!(glyphs[0].glyph().unwrap().color, 0xffff_0000);
    }

    /// A row-1 glyph whose ink overhangs the row top is not row 0.
    ///
    /// Otherwise the nvim indent-guide `│` vanishes under the cursor.
    #[test]
    fn row_below_overhang_is_not_cursor_row() {
        let mut glyphs = [glyph_at_pos(Vec2::new(58.0, 33.0), Vec2::new(4.0, 37.0))];
        invert_cursor_cell(&mut glyphs, 0, 3, 17.0, 34.0, 17.0, 0, 0xffff_ffff);
        assert_eq!(glyphs[0].glyph().unwrap().pos.x, 58.0, "row-1 glyph must not re-center");
        assert_eq!(glyphs[0].glyph().unwrap().pos.y, 33.0);
        assert_eq!(glyphs[0].glyph().unwrap().color, 0xffff_0000);
    }

    /// A normal glyph keeps its natural x.
    ///
    /// Re-centering shifted it by its bearing asymmetry.
    #[test]
    fn cursor_does_not_recenter_normal_glyph() {
        let mut glyphs = [glyph_at_pos(Vec2::new(19.0, 5.0), Vec2::new(14.0, 21.0))];
        invert_cursor_cell(&mut glyphs, 0, 1, 17.0, 34.0, 17.0, 0, 0xffff_ffff);
        assert_eq!(
            glyphs[0].glyph().unwrap().pos.x,
            19.0,
            "normal glyph must keep its natural x (no 0.5px jitter)"
        );
        assert_eq!(glyphs[0].glyph().unwrap().color, 0xffff_ffff);
    }

    /// A 2-cell cursor inverts both columns of a wide glyph.
    ///
    /// A ZWJ family emoji's two members at adjacent cells.
    #[test]
    fn wide_cursor_inverts_both_columns() {
        let mut glyphs = [
            glyph_at_pos(Vec2::new(17.4, 9.0), Vec2::new(16.1, 16.1)),
            glyph_at_pos(Vec2::new(34.4, 9.0), Vec2::new(16.1, 16.1)),
            // A neighbour at column 3 must not be inverted.
            glyph_at_pos(Vec2::new(51.0, 9.0), Vec2::new(14.0, 21.0)),
        ];
        // Cursor snapped to the family's leading cell, col 1, spanning 2
        // cells, block_w 2 x 17.
        invert_cursor_cell(&mut glyphs, 0, 1, 17.0, 34.0, 34.0, 0, 0xffff_ffff);
        assert_eq!(glyphs[0].glyph().unwrap().color, 0xffff_ffff, "man must invert");
        assert_eq!(glyphs[1].glyph().unwrap().color, 0xffff_ffff, "woman must invert");
        assert_eq!(
            glyphs[2].glyph().unwrap().color,
            0xffff_0000,
            "the neighbour at col 3 must stay untouched"
        );
    }

    /// Color glyph, emoji in the cursor cell must not be tinted.
    ///
    /// A color glyph samples its own `RGBA`, so re-coloring flashes
    /// it to the cursor bg.
    #[test]
    fn color_glyph_is_not_tinted_by_the_cursor() {
        let mut glyphs = [Primitive::Glyph(GlyphPrimitive::new(
            Vec2::new(34.8, 2.0),
            Vec2::new(32.3, 32.3),
            0,
            true,
            false,
            0.0,
            32.3,
            U16Vec2::new(1, 1),
            U16Vec2::new(32, 32),
            0x101010ff,
            GlyphKind::Colr,
            1,
        ))];
        invert_cursor_cell(&mut glyphs, 0, 2, 17.0, 34.0, 17.0, 0, 0xffff_ffff);
        assert_eq!(
            glyphs[0].glyph().unwrap().color,
            0x101010ff,
            "a color emoji under the cursor must keep its own color"
        );
        assert_eq!(glyphs[0].glyph().unwrap().bg_color, 0);
    }

    /// Right-column braille dot has a large left bearing.
    ///
    /// Its ink origin sits in the next cell, so the cursor match uses the
    /// stored cell column, not the ink origin.
    #[test]
    fn right_column_braille_dot_is_not_inverted_by_the_neighbour_cursor() {
        let mut glyphs = [Primitive::Glyph(GlyphPrimitive::new(
            Vec2::new(10.0, 1.0),
            Vec2::new(7.0, 25.0),
            0,
            true,
            false,
            0.0,
            7.0,
            U16Vec2::new(1, 26),
            U16Vec2::new(7, 6),
            0xffff_0000,
            GlyphKind::Outline,
            0,
        ))];
        invert_cursor_cell(&mut glyphs, 0, 1, 17.0, 34.0, 17.0, 0, 0xffff_ffff);
        assert_eq!(
            glyphs[0].glyph().unwrap().color,
            0xffff_0000,
            "⠸ at cell 0 must not be inverted by the cell-1 cursor"
        );
        assert_eq!(glyphs[0].glyph().unwrap().bg_color, 0);
    }

    /// A mark that overhangs the bottom of its row, a Khmer below-vowel, is
    /// still inverted with its base: its ink center sits in the next row, but
    /// its row comes from the base.
    #[test]
    fn bottom_overhanging_mark_is_inverted_with_its_base() {
        let mut base = glyph_at_pos(Vec2::new(5.0, 5.0), Vec2::new(13.0, 18.0));
        if let Some(g) = base.glyph_mut() {
            g.cells = 1;
        }
        let mut mark = glyph_at_pos(Vec2::new(12.0, 34.0), Vec2::new(4.0, 7.0));
        if let Some(g) = mark.glyph_mut() {
            g.cells = 0;
            g.cell_col = 0;
        }

        let mut glyphs = [base, mark];
        invert_cursor_cell(&mut glyphs, 0, 0, 17.0, 34.0, 17.0, 0, 0xffff_ffff);
        // The mark's center is at 37.5, row 1, but it must invert with its base.
        assert_eq!(
            glyphs[1].glyph().unwrap().color,
            0xffff_ffff,
            "below-vowel must invert with its base"
        );
        assert_eq!(glyphs[1].glyph().unwrap().bg_color, 0, "below-vowel bg is behind color");
    }
}
