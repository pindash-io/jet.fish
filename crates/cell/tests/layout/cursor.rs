// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor quads: block/bar/underline, hollow outlines, and the blink phases.

use jetfish_primitive::CURSOR_PAGE;

use super::*;

/// Blurred, unfocused block cursor reaches the layout as a hollow
/// outline: four solid edges, no fill, no text inversion.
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
    // Blurred block cursor = 4 hollow edges, the x text glyph is not inverted, so
    // there is no fill rect over it.
    assert_eq!(solids.len(), 4, "blurred block cursor must be 4 hollow edges, got {solids:?}");
}

/// Blurred split pane has the os window focused but is not the active
/// pane: its block cursor stays hollow and steady, no blink, so only the
/// one active pane blinks.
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

/// Cursor blink phase produces two distinct cached layouts.
///
/// Blink-on adds the cursor-colored block, + inverts the text, blink-off
/// replaces it with an invisible default-bg placeholder so the bottom glue
/// stays stable across the blink. The double-buffered vertex upload relies on
/// these two states being distinct so the blink flip can swap buffers instead
/// of re-uploading.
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

    // Save the shared phase so the test restores it, the subsequent cursor tests
    // assume the cursor is visible, i.e. blink on. Restored on drop, so a failing
    // assertion can't leak the flipped phase into the next test.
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

    // Blink off: the block is swapped for an invisible default-bg
    // placeholder, same span, no fill.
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

/// Blurred split pane turns the bar cursor hollow, a thin outline, like
/// the block cursor, and it stops blinking. It never disappears.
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
    // The blurred bar falls back to the full-cell hollow outline, a 2px bar
    // outline is visually indistinguishable from the solid bar, so the top edge
    // must span the whole cell, not just the 2px bar width.
    assert_eq!(
        solids[0].size().x,
        cw,
        "blurred bar cursor must use the full-cell outline, got {solids:?}"
    );
}

/// `toggle_cursor_blink` must only mark the layout dirty: the host flips the
/// shared phase once per tick, so a per-surface flip would toggle it N times
/// and cancel out, the new-tab cursor never blinked.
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

/// Splitting resizes the old pane and deactivates it. The resize clears the
/// layout cache, so the next render must still produce the hollow cursor:
/// the deactivation must not be lost across the resize.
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

/// The cursor block must sit on the cursor page so it draws over the
/// selection tint but under the text glyphs, the inverted glyph shows through.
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

/// The cursor over the `-` between two CJK cells must not drop the
/// following CJK glyph: the cursor range is the arrow, not the ZWSP
/// separator pushed before it.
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

/// The full CJK test case: `詠泳咏`-`怺栐咏水`. The cursor over the arrow keeps
/// every glyph. The cursor range is the arrow cell, not the ZWSPs around it.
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

/// Renders `input` and asserts the block cursor pins to `cell`, not to a
/// packed glyph's advance.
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

/// The block cursor must pin to the cell grid, not to a packed glyph's
/// advance: on a mono glyph, past a lone glyph, and after a trailing space.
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

/// nvim spell-check: a curly underline (`4:3` + `58:2::...`) under a word.
/// The block cursor on the word recolors the wave under it to the cursor's
/// text color (the inverted background) and lifts it over the block, so it
/// stays visible instead of being covered by the cursor.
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
    // nvim spell-check: `config` with a red curly underline, then the cursor
    // steps back onto the `g`.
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

/// The wave overhangs its cell bottom by a few pixels, so it must not be
/// recolored by a cursor on the *next* row. Without the row match, the
/// overhang overlaps the row below and the previous line's wave flips color
/// as the cursor moves down.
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
    // `config` with a red curly underline on row 0, then a newline puts the
    // cursor on row 1, away from the wave.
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

/// A bar or underline cursor does not invert the text, so the spell-check
/// wave must keep its color instead of being recolored to the background
/// (which would make it invisible).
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
    // `config` with a red curly underline, a steady bar cursor, then the
    // cursor steps onto the `g`.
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

/// A reverse-video cursor must keep a CJK glyph on its cell, whether the
/// cursor lands before or on top of it.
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
