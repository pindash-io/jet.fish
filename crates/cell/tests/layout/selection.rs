// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Selection rects and ligature breaking at the selection edges.

use super::*;

/// Selection covering part of a multi-cell ligature, `...` must break it
/// into three cell-mapped periods: the per-cell highlight maps onto
/// individual glyphs, so a partial `...` must not stay one glyph.
#[test]
fn selection_breaks_dots_ligature() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(12, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 12.0 * cw;

    // No selection: one ligature glyph.
    let ligature = layout_glyphs(&mut ct, width);
    let masks: Vec<_> = ligature.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(masks.len(), 1, "unselected `...` must be one ligature");

    // Select the first two dots: the selection splits at its edges, so the
    // two selected dots stay one `period_period.liga` and the lone trailing
    // dot is separate.
    ct.set_selection(SelectionState::Linear {
        anchor: CellPoint { col: 0, line: 0 },
        active: CellPoint { col: 1, line: 0 },
    });
    let selected = layout_glyphs(&mut ct, width);
    let masks: Vec<_> = selected.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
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

/// Selecting a middle cell must isolate only that cell.
///
/// Unselected dots before and after it keep their own ligatures, `..`,+
/// `.` + `..`) instead of the whole rest of the line being shaped with
/// ligatures disabled.
#[test]
fn selection_keeps_unselected_ligatures_on_both_sides() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(12, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 12.0 * cw;

    ct.set_selection(SelectionState::Linear {
        anchor: CellPoint { col: 2, line: 0 },
        active: CellPoint { col: 2, line: 0 },
    });
    let glyphs = layout_glyphs(&mut ct, width);
    let masks: Vec<_> = glyphs.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(masks.len(), 3, "selecting the middle dot must shape `..` + `.` + `..`");
    assert!(masks[0].size().x > cw, "leading dots keep their ligature");
    assert!(masks[1].size().x <= cw, "the selected dot is isolated");
    assert!(masks[2].size().x > cw, "trailing dots keep their ligature");
}

/// Per-line shape cache must also key on inverse.
///
/// Applying `SGR` 7 to two of three dots after the un-inverted `...` was
/// already laid out must invalidate the cached ligature and re-shape into
/// `..` + `.`.
#[test]
fn inverse_change_invalidates_the_cached_dots_ligature() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(12, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 12.0 * cw;

    // Cache the un-inverted ligature.
    let before = layout_glyphs(&mut ct, width);
    let masks_before: Vec<_> =
        before.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(masks_before.len(), 1, "un-inverted `...` is one ligature");

    // Overwrite the first two dots with `SGR` 7 reverse, `\r` + 2 dots.
    let mut parser = vtty::Parser::new();
    parser.advance(&mut ct.0.state, b"\r\x1b[7m..\x1b[27m");
    ct.0.state.flush();

    let after = layout_glyphs(&mut ct, width);
    let masks_after: Vec<_> = after.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(masks_after.len(), 2, "inverse change must invalidate the cached ligature");
}

#[test]
fn selection_does_not_shift_non_ligature_glyphs() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(12, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 12.0 * cw;

    let mask_ys = |glyphs: &[Primitive]| -> Vec<f32> {
        glyphs.iter().filter(|g| is_outline(g) && g.size().y > 0.0).map(|g| g.pos().y).collect()
    };

    let plain = layout_glyphs(&mut ct, width);
    let plain_ys = mask_ys(&plain);

    ct.set_selection(SelectionState::Linear {
        anchor: CellPoint { col: 1, line: 0 },
        active: CellPoint { col: 1, line: 0 },
    });
    let selected = layout_glyphs(&mut ct, width);
    let selected_ys = mask_ys(&selected);

    assert_eq!(
        selected_ys, plain_ys,
        "selecting `4` in `14:06` must not shift the other glyphs vertically"
    );
}

/// Selecting `---` must split the shaping run at the selection boundary while
/// keeping `calt` on both sides, no calt-off: `--->`-to-`---` + `>`, and
/// `---->`-to-`---` + `->`. Each range then shapes its own arrow ligature.
#[test]
fn selection_splits_arrow_at_the_boundary() {
    use core::range::Range;

    use jetfish_term::CellSpansBuilder;
    for (input, expected) in [(&b"--->"[..], &[3][..]), (&b"---->"[..], &[3][..])] {
        let screen = type_test_screen(input);
        let cells = screen.visible_cells_at(0);
        let mut b = CellSpansBuilder::default();
        // Select the three leading dashes, `cols 0..=2`.
        b.begin(None, Some(Range { start: 0, end: 3 }));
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

/// Selecting the leading `#` of a `#`-prefixed ligature must split the shaping
/// run at the `#`/next boundary. Lilex's `calt` replaces a leading `#` with an
/// *empty* glyph and hands the combined 2-cell outline to the following
/// character (`{` `[` `:` `=` `!` `(` `?` `#`), so an unbroken pair makes the
/// `#` vanish at a selection edge.
#[test]
fn selection_splits_hash_ligatures_at_the_boundary() {
    use core::range::Range;

    use jetfish_term::CellSpansBuilder;
    for (input, expected) in [
        (&b"#[x"[..], &[1][..]),
        (&b"#{x"[..], &[1][..]),
        (&b"#:x"[..], &[1][..]),
        (&b"#=x"[..], &[1][..]),
        (&b"#!x"[..], &[1][..]),
        (&b"#(x"[..], &[1][..]),
        (&b"#?x"[..], &[1][..]),
        (&b"##x"[..], &[1][..]),
    ] {
        let screen = type_test_screen(input);
        let cells = screen.visible_cells_at(0);
        let mut b = CellSpansBuilder::default();
        // Select only the leading `#`, col 0: the edge is at `#`/next.
        b.begin(None, Some(Range { start: 0, end: 1 }));
        for (i, cell) in cells.cells.iter().enumerate() {
            b.push_cell(cell, &screen.styles, cells.combining(i));
        }
        assert_eq!(
            b.shaping_splits(),
            expected,
            "{:?} selected `#` must split once at byte 1",
            String::from_utf8_lossy(input),
        );
    }
}

/// A `SGR` 48, copy-mode selection over `中-` must leave the following `泳`
/// unselected and unstyled: the selection background stops at the `-`, not
/// the `泳`'s packed ink.
#[test]
fn sgr48_selection_keeps_the_following_cjk_glyph() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "中→泳".as_bytes());
    // Pi's copy-mode selection: re-paint `中`- with a pink background, the
    // cursor, and the `泳` stays after it.
    parser.advance(
        &mut state,
        b"\x1b[1;1H\x1b[38;2;255;252;240;48;2;184;70;132m\xe4\xb8\xad\x1b[1;3H\xe2\x86\x92\x1b[1;5H\x1b[49m",
    );
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.is_outline())
        .map(|g| (g.cell_col, g.bg_color))
        .collect();
    // `泳` is cell 3, and its background must stay default, a is = 0.
    let you = outline.iter().find(|&&(c, _)| c == 3).expect("the 泳 glyph");
    assert_eq!(you.1, 0, "the 泳 glyph must not take the selection background, got {outline:?}");
    let pink = vtty::rgba_to_u32([184.0 / 255.0, 70.0 / 255.0, 132.0 / 255.0, 1.0]);
    let bg_right = glyphs
        .iter()
        .filter_map(|p| p.path())
        .filter(|p| p.color == pink)
        .map(|p| p.pos.x + p.size.x)
        .fold(0.0_f32, f32::max);
    let you_ink = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.cell_col == 3)
        .map(|g| g.pos.x)
        .unwrap_or(0.0);
    assert!(
        bg_right <= you_ink + 1.0,
        "the selection background must stop before the 泳 ink (bg_right={bg_right}, you_ink={you_ink})"
    );
}

/// Moving a `SGR` 48 selection from `中-` to include `泳` must repaint the
/// `泳` background: the assembled-glyph cache must not keep the stale
/// unselected background.
#[test]
fn sgr48_selection_move_repaints_the_cjk_glyph() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let render = |sel_you: bool| -> u32 {
        let mut state = CellScreen::new(Grid::new(80, 0));
        state.set_rows(1);
        state.set_cell_size(cw as usize, cell_h as usize);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut state, "中→泳".as_bytes());
        if sel_you {
            // Select all three cells.
            parser.advance(
                &mut state,
                b"\x1b[1;1H\x1b[48;2;184;70;132m\xe4\xb8\xad\x1b[1;3H\xe2\x86\x92\x1b[1;4H\xe6\xb3\xb3\x1b[1;6H\x1b[49m",
            );
        } else {
            // Select only `中`-.
            parser.advance(
                &mut state,
                b"\x1b[1;1H\x1b[48;2;184;70;132m\xe4\xb8\xad\x1b[1;3H\xe2\x86\x92\x1b[1;5H\x1b[49m",
            );
        }
        state.flush();
        let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
        let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
        glyphs
            .iter()
            .filter_map(|p| p.glyph())
            .find(|g| g.cell_col == 3)
            .map(|g| g.bg_color)
            .unwrap_or(0)
    };
    let unselected = render(false);
    let selected = render(true);
    assert_ne!(
        unselected, selected,
        "selecting 泳 must change its background (unselected={unselected}, selected={selected})"
    );
    assert_eq!(unselected, 0, "unselected 泳 must keep the default background");
}

/// The full CJK test case: selecting through the arrow, `詠泳咏`- must keep
/// every following glyph clean and unselected.
#[test]
fn sgr48_selection_over_the_full_cjk_string_keeps_every_glyph() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "詠泳咏→↔怺栐咏水".as_bytes());
    // Select `詠泳咏`-, cells 0..7, the first arrow painted with the selection bg.
    parser.advance(
        &mut state,
        b"\x1b[1;1H\x1b[48;2;184;70;132m\xe8\xa9\xa0\x1b[1;3H\xe6\xb3\xb3\x1b[1;5H\xe5\x92\x8f\x1b[1;7H\xe2\x86\x92\x1b[1;8H\x1b[49m",
    );
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.is_outline())
        .map(|g| (g.cell_col as usize, g.bg_color))
        .collect();
    let pink = vtty::rgba_to_u32([184.0 / 255.0, 70.0 / 255.0, 132.0 / 255.0, 1.0]);
    for cell in [0_usize, 2, 4, 6] {
        let g = outline
            .iter()
            .find(|&&(c, _)| c == cell)
            .unwrap_or_else(|| panic!("cell {cell} missing, got {outline:?}"));
        assert_eq!(g.1, pink, "cell {cell} must be selected, got {outline:?}");
    }
    for cell in [7_usize, 8, 10, 12, 14] {
        let g = outline
            .iter()
            .find(|&&(c, _)| c == cell)
            .unwrap_or_else(|| panic!("cell {cell} missing, got {outline:?}"));
        assert_eq!(g.1, 0, "cell {cell} must stay default, got {outline:?}");
    }
}

/// With a prefix before the CJK run, the style split around the arrow emits
/// the ZWSP after it as its own run. That run must consume its own zero-width
/// mark, or the following `泳` lands two cells late.
#[test]
fn sgr48_selection_with_prefix_keeps_the_following_cjk_on_cell() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(
        &mut state,
        "                 │ I reproduced 中→泳 headlessly and the terminal side is not".as_bytes(),
    );
    state.flush();
    // Pi's copy-mode selection over `中`-, pink, the cursor stops after it.
    parser.advance(
        &mut state,
        b"\x1b[1;33H\x1b[38;2;255;252;240;48;2;184;70;132m\xe4\xb8\xad\x1b[1;35H\xe2\x86\x92\x1b[1;37H\x1b[49m",
    );
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let you = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.is_outline() && g.size.x >= cw * 1.5 && g.cell_col > 33)
        .expect("the 泳 glyph must be present after the arrow");
    assert_eq!(
        you.cell_col as usize, 35,
        "the 泳 glyph must stay on cell 35 after the arrow selection, got cell {}",
        you.cell_col
    );
    assert_eq!(you.bg_color, 0, "the 泳 glyph must keep the default background");
}

/// Pi's drag re-echo changes the foreground of the selected run and stops at
/// the arrow with a trailing color reset. The style split around -<-> must keep
/// the following CJK run intact, not collapse it to empty glyphs.
#[test]
fn sgr48_fg_change_over_the_arrow_keeps_the_following_cjk() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "詠泳咏→↔怺栐咏水".as_bytes());
    parser.advance(
        &mut state,
        b"\x1b[1;1H\x1b[0;38;2;255;252;240;48;2;184;70;132m\xe8\xa9\xa0\x1b[1;3H\xe6\xb3\xb3\x1b[1;5H\xe5\x92\x8f\x1b[1;7H\xe2\x86\x92\x1b[1;9H\x1b[0;38;2;184;70;132;49m\x1b[0m",
    );
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let tail: Vec<_> = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.cell_col >= 7)
        .map(|g| (g.cell_col as usize, g.size.x))
        .collect();
    assert!(
        tail.iter().all(|&(_, s)| s > 10.0),
        "the following CJK glyphs must keep their ink, got {tail:?}"
    );
}

/// Renders `input` in a 12x1 screen (optionally the alt buffer) with an
/// optional linear selection, asserting the result splits into a 2-char
/// ligature followed by a lone char: the first outline glyph is wider than
/// one cell and the second fits one cell.
fn assert_ligature_split(input: &str, alt: bool, selection: Option<(u16, u16)>, what: &str) {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    if alt {
        parser.advance(&mut state, b"\x1b[?1049h");
    }
    parser.advance(&mut state, input.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(12, 1), glam::Vec2::new(cw, cell_h), true);
    if let Some((anchor, active)) = selection {
        ct.set_selection(SelectionState::Linear {
            anchor: CellPoint { col: anchor, line: 0 },
            active: CellPoint { col: active, line: 0 },
        });
    }
    let glyphs = layout_glyphs(&mut ct, 12.0 * cw);
    let masks: Vec<_> = glyphs.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(masks.len(), 2, "{what}: must shape as a 2-char ligature + a lone char");
    assert!(masks[0].size().x > cw, "{what}: first glyph must be the 2-char ligature");
    assert!(masks[1].size().x <= cw, "{what}: second glyph must be the lone char");
}

/// Selecting or styling part of a ligature run splits it at the edge: a
/// 2-char ligature stays on the styled side and the remainder is a lone char.
#[test]
fn selection_and_styling_split_ligatures_at_the_edge() {
    for (what, alt, input, selection) in [
        ("main-screen selection", false, "...", Some((0, 1))),
        ("inverse", true, "\x1b[7m..\x1b[27m.", None),
        (
            "background dots",
            true,
            "\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m..\x1b[m\x1b[91m.",
            None,
        ),
        (
            "background arrow",
            true,
            "\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m--\x1b[m\x1b[91m>",
            None,
        ),
    ] {
        assert_ligature_split(input, alt, selection, what);
    }
}
