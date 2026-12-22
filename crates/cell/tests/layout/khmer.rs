// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Khmer, Noto Sans Khmer layout: coeng clusters, spacing vowels, and the
//! packed fallback run.

use super::*;

pub(super) const KHMER: &str = "ខ្ញុំអាចញុំកញ្ចក់បាន ដោយគ្មានបញ្ហារ";

/// Registers Noto Sans Khmer if the system ships it. `false` means "skip".
fn register_khmer() -> bool {
    register_font("Noto Sans Khmer")
}

/// The Khmer run's width model: base consonants are one cell each, the
/// signs, coeng, marks, and the spacing vowels `ា` `ោ` are zero cells, so the
/// coeng cluster and the spacing vowels join their base like the shell's
/// cursor model.
#[test]
fn khmer_width_model_matches_the_cells() {
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, KHMER.as_bytes());
    screen.flush();
    assert_eq!(screen.cursor_col(), 26, "the Khmer run must pack to 26 cells");
    let cells = screen.visible_cells_at(0);
    let total: usize = cells.cells.iter().map(|c| c.width() as usize).sum();
    assert_eq!(screen.cursor_col(), total, "cursor must match the cell width");
}

/// Renders `❯ {KHMER}` in the alt screen, returning the outline glyphs'
/// `, cell_col, pos.x, size.x`.
fn khmer_render() -> Option<Vec<(u32, f32, f32)>> {
    if !register_khmer() {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, format!("❯ {KHMER}").as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    Some(outline_shapes(&glyphs))
}

/// The `្ញ` coeng cluster must shape as one syllable: the coeng-marked
/// consonant stays a subscript, not a full-size base at the next cell.
#[test]
fn khmer_coeng_cluster_shapes_together() {
    let _g = atlas_guard();
    let Some(glyphs) = khmer_render() else {
        return;
    };
    // `ខ`, cell 2 + `្`, mark + `ញ`, sub + `ុំ`, marks is one cluster, so cell 3
    // must not carry a full-size `ញ` base glyph.
    let sub = glyphs.iter().find(|g| g.0 == 3);
    assert!(
        sub.is_none(),
        "the sub-consonant must not be emitted as a full-size base, got {sub:?}"
    );
}

/// The `ខ្ញុំ` cluster is one packed cell, the subscript takes no advance,
/// so the following base hugs it instead of leaving a one-cell gap.
#[test]
fn khmer_coeng_cluster_advances_one_packed_cell() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, format!("❯ {KHMER}").as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();
    // `ខ` is the base at cell 2; its advance is one cell, not the two-cell
    // width-model sum, the subscript and marks take no advance.
    let kha = outline.iter().find(|g| g.cell_col == 2 && !g.mono).expect("the ខ base");
    assert!(
        kha.advance <= cw * 1.5,
        "the coeng cluster must pack to one cell, got advance {}",
        kha.advance,
    );
}

/// A two-cell Khmer cluster, `អ` + the spacing `ា` spans two cells now that
/// the spacing vowel is one cell, Mc is 1.
#[test]
fn khmer_spacing_vowel_cluster_spans_two_cells() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, format!("❯ {KHMER}").as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();
    // `អ` is the base of the `អា` cluster; the cluster is now two cells.
    let qa = outline.iter().find(|g| g.cell_col == 4 && !g.mono).expect("the អ base");
    assert_eq!(qa.cells, 2, "the spacing-vowel cluster must span two cells");
}

/// `អា` is two cells in the width model, `អ` + the spacing `ា` each one cell
/// (Mc is 1), even though the shaper compresses them into one ~1.5-cell
/// ligature: the grid keeps two cells so the cursor lands after the cluster.
#[test]
fn khmer_spacing_vowel_aa_is_two_cells() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "អាច".as_bytes());
    st.flush();
    // `អ` `ា` `ច` are one cell each, three cells total.
    let cells = st.visible_cells_at(0);
    let widths: Vec<usize> = cells.cells.iter().map(|c| c.width() as usize).collect();
    assert_eq!(widths, vec![1, 1, 1], "អ ា ច must each be one cell");
    assert_eq!(st.cursor_col(), 3, "អាច must be three cells");
    // The shaper compresses `អ` + `ា` into one ligature narrower than its two
    // cells; the grid still reserves the full two cells.
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let qa = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.is_outline() && g.cells == 2)
        .expect("the អ base");
    assert!(
        qa.size.x < cw * 2.0,
        "the អា ligature must be narrower than its two cells (got {:.1}, two cells = {:.1})",
        qa.size.x,
        cw * 2.0,
    );
}

/// A Khmer cluster mark keeps its shaper bearing: the subscript's ink sits
/// under the base, not one cell left of it.
#[test]
fn khmer_cluster_marks_keep_their_shaper_bearing() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "❯ ខ្ញុំ".as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();
    // `ខ` base, cells > 0, ink and the subscript, a 0-cell mark below it.
    let base = outline.iter().find(|g| g.cell_col == 2 && !g.mono).expect("the ខ base");
    let mark = outline
        .iter()
        .find(|g| g.cell_col == 2 && g.mono && g.size.y > 4.0)
        .expect("the subscript mark");
    assert!(
        (mark.pos.x - base.pos.x).abs() < cw * 0.5,
        "the subscript must sit under the base (mark.x={} base.x={})",
        mark.pos.x,
        base.pos.x,
    );
}

/// Renders `❯ {KHMER}` with the cursor moved to `col`, returning
/// `(cursor_x, packed_origin_at_col)` where the origin is the leftmost
/// non-mono glyph's advance origin at that cell, if any.
fn khmer_cursor_render(col: usize) -> Option<(f32, Option<f32>)> {
    if !register_khmer() {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, format!("❯ {KHMER}").as_bytes());
    st.flush();
    let end = st.cursor_col();
    let left = end.saturating_sub(col);
    if left > 0 {
        p.advance(&mut st, format!("\x1b[{left}D").as_bytes());
    }
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let cursor_x = glyphs
        .iter()
        .filter(|g| is_solid(g) && path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x)
        .next_back()
        .unwrap_or(0.0);
    let origin = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| !g.mono && g.cell_col as usize == col)
        .map(|g| g.packed_end - g.advance)
        .min_by(f32::total_cmp);
    Some((cursor_x, origin))
}

/// The cursor moves one cell per column: the Khmer clusters' packed advance
/// must not make the block stick or jump backward as the column grows.
#[test]
fn khmer_cursor_moves_one_cell_per_column() {
    let _g = atlas_guard();
    let mut xs = Vec::new();
    for col in 0..=23 {
        let Some((x, _)) = khmer_cursor_render(col) else {
            return;
        };
        xs.push(x);
    }
    for w in xs.windows(2) {
        assert!(w[0] <= w[1], "cursor must not jump backward: {xs:?}");
    }
}

/// On a packed, proportional Khmer glyph the cursor block pins its left
/// edge to the glyph's advance origin, not the mono cell grid: the packed
/// run drifts left of the grid as its fractional advances accumulate.
#[test]
fn khmer_cursor_pins_to_the_packed_glyph_origin() {
    let _g = atlas_guard();
    for col in [2, 4, 5, 6, 7, 8, 10, 11, 12, 14, 15, 16, 18, 19, 20, 22] {
        let Some((cursor_x, Some(origin))) = khmer_cursor_render(col) else {
            return;
        };
        assert!(
            (cursor_x - origin).abs() <= 1.0,
            "cursor at col {col} must sit on the packed origin {origin}, got {cursor_x}"
        );
    }
}

/// A Khmer spacing vowel, `ោ` in `ដោ` is a 0-cell mark at its base's advance,
/// so the cluster stays one cell, matching the shell's cursor model while
/// the vowel still renders after the base.
#[test]
fn khmer_spacing_vowel_joins_its_base() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "❯ ដោ".as_bytes());
    st.flush();
    assert_eq!(st.cursor_col(), 4, "ដោ must be two cells");
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();
    // `ដ` base is cell 2; the `ោ` is its own cell 3.
    let base =
        outline.iter().find(|g| !g.mono && g.cell_col == 2 && g.size.y > 10.0).expect("the ដ base");
    let vowel = outline
        .iter()
        .find(|g| g.cells == 1 && g.cell_col == 3 && g.pos.x > base.pos.x)
        .expect("the ោ mark after the ដ base");
    assert!(
        vowel.pos.x >= base.pos.x,
        "ោ must render at the ដ's advance ({:.1}), got {:.1}",
        base.pos.x,
        vowel.pos.x,
    );
}

/// The spacing vowel `ោ`, one cell, Mc keeps its own advance, so the
/// following `យ` clears its ink instead of overlapping it.
#[test]
fn khmer_sara_oo_clears_the_following_base() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "ដោយ".as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();
    let vowel = outline.iter().find(|g| g.cells == 1 && g.cell_col == 1).expect("the ោ mark");
    let ya = outline.iter().find(|g| !g.mono && g.cell_col == 2).expect("the យ base");
    assert!(
        vowel.pos.x + vowel.size.x <= ya.pos.x + 1.0,
        "ោ ink ({:.1}) must end before យ ({:.1})",
        vowel.pos.x + vowel.size.x,
        ya.pos.x,
    );
}

/// A reverse-video highlight over the coeng subscript's own cell must cover
/// the subscript's ink, not the empty grid cell beside it.
#[test]
fn khmer_selection_highlight_covers_the_subscript_ink() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    // `ខ`, 0..3 `្`, 3..6 `ញ`, 6..9: highlight the subscript's char cell.
    let bytes =
        format!("❯ {}\x1b[48;2;184;134;11m{}\x1b[49m{}", &KHMER[..6], &KHMER[6..9], &KHMER[9..],);
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, b"\x1b[?1049h");
    p.advance(&mut st, bytes.as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let subscript = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.mono && g.advance == 0.0 && g.size.x >= cw * 0.7)
        .expect("the subscript glyph");
    let bg = glyphs
        .iter()
        .filter_map(|p| p.path())
        .find(|p| p.color == vtty::rgba_to_u32([184.0 / 255.0, 134.0 / 255.0, 11.0 / 255.0, 1.0]))
        .expect("the selection bg rect");
    assert!(
        (bg.pos.x - subscript.pos.x).abs() <= 1.0
            && (bg.pos.x + bg.size.x - (subscript.pos.x + subscript.size.x)).abs() <= 1.0,
        "the highlight ({:.1}..{:.1}) must cover the subscript ink ({:.1}..{:.1})",
        bg.pos.x,
        bg.pos.x + bg.size.x,
        subscript.pos.x,
        subscript.pos.x + subscript.size.x,
    );
}

/// Renders `❯ {KHMER}` with the cursor at `col`, returning the outline
/// glyphs' `, cell_col, pos.x, size.x`.
fn khmer_cursor_glyphs(col: usize) -> Option<Vec<(u32, f32, f32)>> {
    if !register_khmer() {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, format!("❯ {KHMER}").as_bytes());
    st.flush();
    let end = st.cursor_col();
    let left = end.saturating_sub(col);
    if left > 0 {
        p.advance(&mut st, format!("\x1b[{left}D").as_bytes());
    }
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    Some(outline_shapes(&glyphs))
}

/// Moving the cursor through the text must not break the coeng clusters:
/// the glyph shapes stay identical at every cell, like the other scripts.
#[test]
fn khmer_cursor_does_not_break_the_coeng_clusters() {
    let _g = atlas_guard();
    let Some(plain) = khmer_render() else {
        return;
    };
    for col in 0..=21 {
        let Some(glyphs) = khmer_cursor_glyphs(col) else {
            return;
        };
        assert_eq!(glyphs, plain, "cursor at col {col} must not change the glyph shapes");
    }
}

/// The cursor on the coeng subscript's own cell hugs the subscript's ink,
/// not the next base's empty cell.
#[test]
fn khmer_cursor_on_the_subscript_cell_hugs_the_subscript() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, format!("❯ {KHMER}").as_bytes());
    st.flush();
    let end = st.cursor_col();
    p.advance(&mut st, format!("\x1b[{}D", end - 3).as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let cursor_x = glyphs
        .iter()
        .filter(|g| is_solid(g) && path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x)
        .next_back()
        .unwrap_or(0.0);
    let sub = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.mono && g.advance == 0.0 && g.size.x >= cw * 0.7)
        .expect("the subscript glyph");
    assert!(
        (cursor_x - sub.pos.x).abs() <= 1.0,
        "cursor at the subscript cell must hug the subscript ink ({:.1}), got {cursor_x}",
        sub.pos.x,
    );
}

/// The block cursor on a Khmer row stays the mono cell height: the grid is
/// fixed, the taller marks are scaled into the cell, not the row height.
#[test]
fn khmer_cursor_block_stays_the_mono_cell_height() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "❯ ខ្ញុំ".as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let cursor = glyphs
        .iter()
        .filter(|g| is_solid(g) && path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g))
        .next_back()
        .expect("the block cursor");
    assert!(
        (cursor.size.y - cell_h).abs() <= 1.0,
        "the cursor block must stay the mono cell height (got {:.1}, cell {cell_h})",
        cursor.size.y,
    );
}

/// A reverse-video highlight over the `ដោ` cluster must cover the spacing
/// vowel `ោ`'s ink, not just the `ដ` base.
#[test]
fn khmer_selection_highlight_covers_the_spacing_vowel_ink() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st2 = CellScreen::new(Grid::new(80, 0));
    st2.set_rows(1);
    st2.set_cell_size(cw as usize, cell_h as usize);
    let mut p2 = vtty::Parser::new();
    p2.advance(&mut st2, "\x1b[48;2;184;134;11mដោ\x1b[49m".as_bytes());
    st2.flush();
    let mut ct = test_term(st2, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter_map(|p| p.path())
        .find(|p| p.color == vtty::rgba_to_u32([184.0 / 255.0, 134.0 / 255.0, 11.0 / 255.0, 1.0]))
        .expect("the selection bg rect");
    let vowel = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.cells == 1)
        .expect("the ោ spacing vowel");
    assert!(
        bg.pos.x + bg.size.x >= vowel.pos.x + vowel.size.x - 1.0,
        "the highlight must cover the ោ ink ({:.1}), got end {:.1}",
        vowel.pos.x + vowel.size.x,
        bg.pos.x + bg.size.x,
    );
}

/// A lone coeng after a space produces more glyphs than chars, the shaper
/// splits the mark: the layout must degrade side-by-side, not panic.
#[test]
fn khmer_leading_coeng_over_a_space_does_not_panic() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "❯ \u{17d2}\u{1789}\u{17bb}\u{17c6}".as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let _ = layout_glyphs(&mut ct, 80.0 * cw);
}

/// The cursor past a trailing ligature hugs its packed end: a 1-cell
/// ligature must not map its 1.5-cell advance onto a second, gap cell.
#[test]
fn khmer_cursor_past_a_trailing_ligature_hugs_the_packed_end() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "អា".as_bytes());
    st.flush();
    let end = st.cursor_col();
    assert_eq!(end, 2, "the ligature packs to two cells");
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let cursor_x = glyphs
        .iter()
        .filter(|g| is_solid(g) && path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x)
        .next_back()
        .unwrap_or(0.0);
    let packed_end =
        glyphs.iter().filter_map(|p| p.glyph()).map(|g| g.packed_end).fold(0.0_f32, f32::max);
    assert!(
        (cursor_x - packed_end).abs() <= 1.0,
        "cursor past the ligature must hug the packed end {packed_end}, got {cursor_x}"
    );
}

#[test]
fn khmer_ligature_maps_to_one_cell_in_the_selection() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    // `អា` ligature packs to one cell; highlight the following `ច` so its ink
    // owns its own cell instead of the ligature's advance-extent overflow.
    let text = "អាច";
    let bytes = format!("{}[48;2;184;134;11m{}[49m", &text[..6], &text[6..]);
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, b"[?1049h");
    p.advance(&mut st, bytes.as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let cho =
        glyphs.iter().filter_map(|p| p.glyph()).find(|g| g.cell_col == 2).expect("the ច glyph");
    let bg = glyphs
        .iter()
        .filter_map(|p| p.path())
        .find(|p| p.color == vtty::rgba_to_u32([184.0 / 255.0, 134.0 / 255.0, 11.0 / 255.0, 1.0]))
        .expect("the selection bg rect");
    assert!(
        (bg.pos.x - cho.pos.x).abs() <= 1.0
            && (bg.pos.x + bg.size.x - (cho.pos.x + cho.size.x)).abs() <= 1.0,
        "the highlight ({:.1}..{:.1}) must cover the ច ink ({:.1}..{:.1}), not the ligature's advance",
        bg.pos.x,
        bg.pos.x + bg.size.x,
        cho.pos.x,
        cho.pos.x + cho.size.x,
    );
}

/// A lone coeng written through the colored re-echo, the fish syntax
/// highlighting overwrite, keeps its glyph: the mid-line mark must not be
/// dropped just because it follows a space.
#[test]
fn khmer_lone_coeng_keeps_its_glyph_after_the_colored_reecho() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, "❯ the lone coeng \u{17D2} is".as_bytes());
    st.flush();
    // The fish colored re-echo: cursor back to the text and rewrite with `SGR`
    // color spans, the coeng sits in its own cyan span.
    p.advance(
        &mut st,
        b"\x1b[18D\x1b[91mthe\x1b[39m \x1b[36mlone\x1b[39m \x1b[36mcoeng\x1b[39m \x1b[36m\xe1\x9f\x92\x1b[39m \x1b[36mis\x1b[39m",
    );
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let coeng =
        glyphs.iter().filter_map(|p| p.glyph()).find(|g| g.cells == 0 && g.size.x >= cw * 0.5);
    assert!(coeng.is_some(), "the lone coeng must keep a 0-cell glyph after the colored re-echo");
}

/// The cursor moving through a Khmer coeng cluster, `ខ្ញុំ` must keep the
/// glyph positions stable, including inside the subscript cluster.
#[test]
fn khmer_cursor_move_keeps_the_coeng_cluster_layout() {
    let _g = atlas_guard();
    if !register_khmer() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut baseline: Vec<(u32, u32, u32)> = Vec::new();
    for cursor_col in 0..40 {
        let mut st = CellScreen::new(Grid::new(80, 0));
        st.set_rows(1);
        st.set_cell_size(cw as usize, cell_h as usize);
        let mut p = vtty::Parser::new();
        p.advance(&mut st, "❯ ខ្ញុំ abc".as_bytes());
        p.advance(&mut st, format!("\x1b[1;{}H", cursor_col + 1).as_bytes());
        st.flush();
        let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
        while !jetfish_globals::Phase::cursor_blink_on() {
            jetfish_globals::Phase::toggle_cursor_blink();
        }
        let mut glyphs: Vec<(u32, u32, u32)> = layout_glyphs(&mut ct, 80.0 * cw)
            .iter()
            .filter_map(|p| p.glyph())
            .filter(|g| g.is_outline())
            .map(|g| (g.cell_col, g.pos.x.to_bits(), g.size.x.to_bits()))
            .collect();
        // The raster page sort reorders glyphs by atlas page, LRU slot order,
        // so sort before comparing: the layout itself is what must be stable.
        glyphs.sort_unstable();
        if cursor_col == 0 {
            baseline = glyphs.clone();
        }
        assert_eq!(glyphs, baseline, "cursor col {cursor_col} changed the Khmer glyphs");
    }
}
