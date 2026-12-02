// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor quads: block/bar/underline, hollow outlines, and the blink phases.

use super::*;

/// The blurred (unfocused) block cursor reaches the layout as a hollow
/// outline: four solid edges, no fill, no text inversion.
#[test]
fn blurred_block_cursor_is_hollow_outline() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    // Blurred block cursor = 4 hollow edges (the x text glyph is not
    // inverted, so there is no fill rect over it).
    assert_eq!(
        solids.len(),
        4,
        "blurred block cursor must be 4 hollow edges, got {solids:?}"
    );
}

/// A blurred split pane has the os window focused but is not the active
/// pane: its block cursor stays hollow and steady (no blink), so only the
/// one active pane blinks.
#[test]
fn inactive_split_pane_cursor_is_hollow_and_steady() {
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
    parser.advance(&mut state, b"x");
    state.flush();

    // Window focused (true) but this pane is not the active split.
    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    ct.set_activated(false);
    assert!(
        !ct.cursor_blink(),
        "an inactive split pane must not blink its cursor"
    );

    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(
        solids.len(),
        4,
        "inactive split pane must be hollow, got {solids:?}"
    );
}

/// The cursor blink phase produces two distinct cached layouts.
///
/// Blink-on adds the cursor-colored block (+ inverts the text), blink-off
/// replaces it with an invisible default-bg placeholder so the bottom glue
/// stays stable across the blink. The double-buffered vertex upload relies on
/// these two states being distinct so the blink flip can swap buffers instead
/// of re-uploading.
#[test]
fn cursor_blink_phase_switches_between_two_distinct_layouts() {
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
    parser.advance(&mut state, b"x");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;

    // Save the shared phase so the test restores it (the subsequent cursor
    // tests assume the cursor is visible, i.e. blink on).
    let initial_phase = jetfish_globals::Phase::cursor_blink_on();

    // Blink on: the active block cursor adds a solid fill rect.
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let on = layout_glyphs(&mut ct, width);
    let on_solids: Vec<_> = on
        .iter()
        .filter(|g| is_solid(g))
        .map(|g| path(g).color)
        .collect();
    let on_text: Vec<_> = on
        .iter()
        .filter(|g| is_outline(g))
        .map(|g| glyph(g).color)
        .collect();

    // Blink off: the block is swapped for an invisible default-bg
    // placeholder (same span, no fill).
    while jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let off = layout_glyphs(&mut ct, width);
    let off_solids: Vec<_> = off
        .iter()
        .filter(|g| is_solid(g))
        .map(|g| path(g).color)
        .collect();
    let off_text: Vec<_> = off
        .iter()
        .filter(|g| is_outline(g))
        .map(|g| glyph(g).color)
        .collect();

    assert_eq!(
        on_solids.len(),
        off_solids.len(),
        "blink must keep the cursor cell solid (block vs placeholder)"
    );
    assert_ne!(
        on_solids, off_solids,
        "blink must swap the cursor solid's color (on={on_solids:?} off={off_solids:?})"
    );
    assert_eq!(
        on_text.len(),
        off_text.len(),
        "blink must not change the text glyph count"
    );

    // Restore the shared phase so later cursor tests see their expected state.
    while jetfish_globals::Phase::cursor_blink_on() != initial_phase {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
}

/// A blurred split pane turns the bar cursor hollow (a thin outline), like
/// the block cursor, and it stops blinking. It never disappears.
#[test]
fn inactive_split_pane_bar_cursor_turns_hollow() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    ct.set_activated(false);
    assert!(!ct.cursor_blink(), "a blurred pane must not blink");

    let width = 80.0 * cw;
    let glyphs = layout_glyphs(&mut ct, width);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(
        solids.len(),
        4,
        "blurred bar cursor must be a hollow outline, got {solids:?}"
    );
    // The blurred bar falls back to the full-cell hollow outline (a 2px bar
    // outline is visually indistinguishable from the solid bar), so the top
    // edge must span the whole cell, not just the 2px bar width.
    assert_eq!(
        solids[0].size().x,
        cw,
        "blurred bar cursor must use the full-cell outline, got {solids:?}"
    );
}

/// `toggle_cursor_blink` must only mark the layout dirty: the host flips the
/// shared phase once per tick, so a per-surface flip would toggle it N times
/// and cancel out (the new-tab cursor never blinked).
#[test]
fn toggle_cursor_blink_marks_dirty_without_flipping_the_shared_phase() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut ct = test_term(
        state,
        U16Vec2::new(80, 5),
        glam::Vec2::new(cw, cell_h),
        true,
    );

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
    parser.advance(&mut state, b"x");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 25),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    // The split flow: deactivate the old pane, then halve its width.
    ct.set_activated(false);
    ct.resize(glam::Vec2::new(40.0 * cw, 25.0 * cell_h));

    let glyphs = layout_glyphs(&mut ct, 40.0 * cw);
    let solids: Vec<_> = glyphs.iter().filter(|g| is_solid(g)).collect();
    assert_eq!(
        solids.len(),
        4,
        "deactivated + resized cursor must stay hollow, got {solids:?}"
    );
}

#[test]
fn cursor_on_trailing_blank_line_stays_in_view() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 25),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = cw * 12.0;
    let view_h = cell_h * 25.0;
    let _ = ct.layout(width, 0.0, view_h).unwrap();

    let view_start = ct.0.extend.view_start;
    let cursor_abs = ct.0.extend.archive.line_count.max(0) as usize + ct.0.state.cursor_row();
    assert!(
        cursor_abs >= view_start && cursor_abs < view_start + 25,
        "cursor abs {cursor_abs} must be inside [{view_start}, {})",
        view_start + 25,
    );
}
