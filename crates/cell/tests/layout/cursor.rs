// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor quads: block/bar/underline, hollow outlines, and the blink phases.

use jetfish_primitive::CURSOR_PAGE;

use super::*;

/// The blurred block cursor is a hollow outline, no fill.
#[test]
fn blurred_block_cursor_is_hollow_outline() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    // Type one char so the cursor sits after it.
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"x");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    // The blurred cursor has 4 hollow edges; the glyph is not inverted.
    assert_eq!(solids.len(), 4, "blurred block cursor must be 4 hollow edges, got {solids:?}");
}

/// A blurred pane's cursor stays hollow and steady; only the active pane blinks.
#[test]
fn inactive_split_pane_cursor_is_hollow_and_steady() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"x");
    state.flush();

    // Window focused, true but this pane is not the active split.
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    ct.set_activated(false);
    assert!(!ct.cursor_blink(), "an inactive split pane must not blink its cursor");

    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(solids.len(), 4, "inactive split pane must be hollow, got {solids:?}");
}

/// Blink on/off produces two distinct cached layouts.
#[test]
fn cursor_blink_phase_switches_between_two_distinct_layouts() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"x");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;

    // Save/restore the shared blink phase so a failing assertion can't leak.
    let initial_phase = jetfish_globals::Phase::cursor_blink_on();
    let _restore = std::mem::DropGuard::new(initial_phase, |initial| {
        while jetfish_globals::Phase::cursor_blink_on() != initial {
            jetfish_globals::Phase::toggle_cursor_blink();
        }
    });

    // Blink on: the active block cursor adds a solid fill rect.
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let on = layout_glyphs(&mut ct, width);
    let on_solids: Vec<_> = on.iter().filter(|g| is_solid(g)).map(|g| path(g).color).collect();
    let on_text: Vec<_> = on.iter().filter(|g| is_outline(g)).map(|g| glyph(g).color).collect();

    // Blink off: an invisible default-bg placeholder, same span.
    while jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let off = layout_glyphs(&mut ct, width);
    let off_solids: Vec<_> = off.iter().filter(|g| is_solid(g)).map(|g| path(g).color).collect();
    let off_text: Vec<_> = off.iter().filter(|g| is_outline(g)).map(|g| glyph(g).color).collect();

    assert_eq!(
        on_solids.len(),
        off_solids.len(),
        "blink must keep the cursor cell solid (block vs placeholder)"
    );
    assert_ne!(
        on_solids, off_solids,
        "blink must swap the cursor solid's color (on={on_solids:?} off={off_solids:?})"
    );
    assert_eq!(on_text.len(), off_text.len(), "blink must not change the text glyph count");
}

/// A blurred bar cursor is a hollow outline and stops blinking.
#[test]
fn inactive_split_pane_bar_cursor_turns_hollow() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    state.buf.cursor_shape = CursorStyle::Bar;
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"x");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    ct.set_activated(false);
    assert!(!ct.cursor_blink(), "a blurred pane must not blink");

    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(solids.len(), 4, "blurred bar cursor must be a hollow outline, got {solids:?}");
    // The blurred bar's top edge spans the whole cell, not the 2px bar.
    assert_eq!(
        solids[0].size().x,
        cw,
        "blurred bar cursor must use the full-cell outline, got {solids:?}"
    );
}

/// `toggle_cursor_blink` only marks the layout dirty, never flips per surface.
#[test]
fn toggle_cursor_blink_marks_dirty_without_flipping_the_shared_phase() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);

    let gen_before = ct.layout_generation();
    let phase_before = jetfish_globals::Phase::cursor_blink_on();
    assert!(ct.toggle_cursor_blink(), "must request a redraw");
    assert_eq!(ct.layout_generation(), gen_before.wrapping_add(1));
    assert_eq!(
        jetfish_globals::Phase::cursor_blink_on(),
        phase_before,
        "the surface must not flip the shared phase"
    );
}

/// Deactivation survives a resize; the cursor stays hollow.
#[test]
fn resize_after_deactivate_keeps_the_cursor_hollow() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"x");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 25), glam::Vec2::new(cw, cell_h), true);
    // The split flow: deactivate the old pane, then halve its width.
    ct.set_activated(false);
    ct.resize(glam::Vec2::new(40.0 * cw, 25.0 * cell_h));

    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(solids.len(), 4, "deactivated + resized cursor must stay hollow, got {solids:?}");
}

#[test]
fn cursor_on_trailing_blank_line_stays_in_view() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..30 {
        parser.advance(&mut state, format!("line{i:02}\r\n").as_bytes());
    }
    state.flush();

    assert_eq!(
        state.content_line_count(),
        30,
        "the cursor's trailing blank line must be trimmed from content"
    );
    assert_eq!(state.cursor_row(), 30);
    assert_eq!(state.line_count(), 31);

    let mut ct = test_term(state, U16Vec2::new(12, 25), glam::Vec2::new(cw, cell_h), true);
    let width = cw * 12.0;
    let view_h = cell_h * 25.0;
    let _ = ct.layout(width, 0.0, view_h).unwrap();

    let view_start = ct.0.ext.view.start;
    let cursor_abs =
        ct.0.ext.scrollback.archive.line_count.max(0) as usize + ct.0.state.cursor_row();
    assert!(
        cursor_abs >= view_start && cursor_abs < view_start + 25,
        "cursor abs {cursor_abs} must be inside [{view_start}, {})",
        view_start + 25,
    );
}

/// The cursor sits over the selection tint, under the text glyphs.
#[test]
fn cursor_block_draws_on_the_cursor_page() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"x");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, width);
    let cursor = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("block cursor solid");
    assert_eq!(
        cursor.page(),
        u32::MAX - 1,
        "the cursor block must use the cursor page (over the selection tint, under the text)"
    );
}

/// The cursor over the `-` keeps the following CJK glyph.
#[test]
fn cursor_on_the_arrow_keeps_the_following_cjk_glyph() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "中→泳".as_bytes());
    state.flush();
    // `中`, 2:, 1 `泳`, 2: move back onto the arrow, cell 2.
    let end = state.cursor_col();
    let left = end.saturating_sub(2);
    if left > 0 {
        parser.advance(&mut state, format!("\x1b[{left}D").as_bytes());
    }
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.is_outline())
        .map(|g| (g.cell_col, g.pos.x))
        .collect();
    assert!(
        outline.iter().any(|&(c, _)| c == 3),
        "the 泳 glyph must stay after the arrow cursor, got {outline:?}"
    );
}

/// The cursor over the arrow keeps every CJK glyph.
#[test]
fn cursor_on_the_arrow_keeps_the_full_cjk_string() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "詠泳咏→↔怺栐咏水".as_bytes());
    state.flush();
    // Move back onto the first arrow, cell 6: 7 wide chars + two arrows.
    let left = state.cursor_col().saturating_sub(6);
    if left > 0 {
        parser.advance(&mut state, format!("\x1b[{left}D").as_bytes());
    }
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.is_outline())
        .map(|g| g.cell_col as usize)
        .collect();
    for cell in [0_usize, 2, 4, 6, 7, 8, 10, 12, 14] {
        assert!(
            outline.contains(&cell),
            "cell {cell} missing after the arrow cursor, got {outline:?}"
        );
    }
}

/// The block cursor pins to the cell grid, not a glyph's advance.
fn assert_block_cursor_pins_to_cell(input: &str, cell: usize, what: &str) {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, input.as_bytes());
    state.flush();
    assert_eq!(state.cursor_col(), cell, "{what}: cursor sits on cell {cell}");
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let cursor = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("block cursor solid");
    let expected = cell as f32 * cw;
    assert!(
        (path(cursor).pos.x - expected).abs() <= 1.0,
        "{what}: cursor block must sit at cell {cell} ({expected}px), got x={}",
        path(cursor).pos.x,
    );
}

/// The block cursor pins to the cell grid across mono, lone, and space cases.
#[test]
fn block_cursor_pins_to_the_cell_grid() {
    for (what, input, cell) in [
        ("on a mono glyph", "xy\x1b[D", 1),
        ("past a lone glyph", "❯ ", 2),
        ("after a trailing space", "x ", 2),
    ] {
        assert_block_cursor_pins_to_cell(input, cell, what);
    }
}

/// The cursor recolors and lifts the spell-check wave over the block.
#[test]
fn spell_check_wave_follows_the_cursor() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // A red curly underline under `config`, cursor steps onto the `g`.
    parser.advance(&mut state, b"\x1b[4:3m\x1b[58:2::197:59:83mconfig\x1b[0m\x1b[D");
    state.flush();
    assert_eq!(state.cursor_col(), 5, "cursor sits on the g");

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);

    let waves: Vec<&Primitive> = glyphs
        .iter()
        .filter(|g| {
            g.path().is_some_and(|p| matches!(p.shape, PathShape::Underline(UnderlineStyle::Curly)))
        })
        .collect();
    assert_eq!(waves.len(), 6, "one wave per cell of `config`");

    let cursor_text = ct.0.state.shared.theme.defaults.bg;
    let lifted: Vec<&Primitive> =
        waves.iter().copied().filter(|g| path(g).page_index == CURSOR_PAGE).collect();
    assert_eq!(lifted.len(), 1, "only the wave under the cursor lifts over the block");
    assert_eq!(
        path(lifted[0]).color,
        cursor_text,
        "the wave under the cursor follows the cursor's text color"
    );

    // The other five waves stay on page 0 with the spell-check red.
    for g in &waves {
        if path(g).page_index == 0 {
            assert_ne!(path(g).color, cursor_text, "non-cursor waves keep the spell color");
        }
    }
}

/// The wave's overhang is not recolored by a cursor on the next row.
#[test]
fn spell_check_wave_on_the_previous_row_stays_put() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // The cursor moves to row 1, away from the wave.
    parser.advance(&mut state, b"\x1b[4:3m\x1b[58:2::197:59:83mconfig\x1b[0m\n");
    state.flush();
    assert_eq!(state.cursor_row(), 1, "cursor on the next row");

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);

    let waves: Vec<&Primitive> = glyphs
        .iter()
        .filter(|g| {
            g.path().is_some_and(|p| matches!(p.shape, PathShape::Underline(UnderlineStyle::Curly)))
        })
        .collect();
    assert_eq!(waves.len(), 6, "six waves on row 0");
    assert!(
        waves.iter().all(|g| path(g).page_index == 0),
        "no wave lifts: the cursor is on a different row"
    );
}

/// A bar/underline cursor keeps the spell-check wave's color.
#[test]
fn spell_check_wave_stays_under_a_bar_cursor() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // A steady bar cursor steps onto the `g` with the wave.
    parser.advance(&mut state, b"\x1b[4:3m\x1b[58:2::197:59:83mconfig\x1b[0m\x1b[6 q\x1b[D");
    state.flush();
    assert_eq!(state.cursor_col(), 5, "cursor sits on the g");

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);

    let waves: Vec<&Primitive> = glyphs
        .iter()
        .filter(|g| {
            g.path().is_some_and(|p| matches!(p.shape, PathShape::Underline(UnderlineStyle::Curly)))
        })
        .collect();
    assert_eq!(waves.len(), 6, "six waves on the row");
    assert!(waves.iter().all(|g| path(g).page_index == 0), "a bar cursor must not lift the wave");
}

/// A reverse-video cursor keeps a CJK glyph on its cell.
#[test]
fn reverse_cursor_keeps_the_cjk_glyph() {
    for (what, input) in
        [("before", "> \u{4f60}\x1b[7m \x1b[27m"), ("under", "> \x1b[7m\u{4f60}\x1b[27m")]
    {
        let _g = atlas_guard();
        let Some((cw, cell_h)) = test_font() else {
            return;
        };
        let mut state = CellScreen::new(Grid::new(80, 0));
        state.set_rows(1);
        state.set_cell_size(cw as usize, cell_h as usize);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut state, input.as_bytes());
        state.flush();
        let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
        let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
        let outline: Vec<_> = glyphs
            .iter()
            .filter_map(|p| p.glyph())
            .filter(|g| g.is_outline())
            .map(|g| g.cell_col)
            .collect();
        assert!(outline.contains(&2), "{what}: the CJK glyph must stay on cell 2, got {outline:?}",);
    }
}
