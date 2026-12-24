// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph quads: icon sizing, mark placement, and click-to-cell mapping.

use jetfish_text::Raster;

use super::*;

/// Nerd Font icon, `` must be scaled to the cell grid height, not the
/// per-line parley height: the parley line box grows when the line mixes
/// the icon font with the text font, so `:` and `` used to rasterize
/// the icon at different sizes. Both must produce the same quad size.
#[test]
fn nerd_icon_size_is_cell_grid_based_not_line_based() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, ":\n\n".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    // Warm the atlas, then re-layout with the glyphs cached.
    let _ = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();
    let _ = Raster::shared().drain(1);
    ct.0.ext.shaping.layout_gen = ct.0.ext.shaping.layout_gen.wrapping_add(1);
    let GlyphBatch { glyphs, .. } = ct.layout(width, 0.0, 5.0 * cell_h).unwrap();

    // The icon is the mask glyph spanning a full cell, the ZWSP grapheme breaker
    // is 1×0 and the `:` is narrower than a cell.
    let icon = |row: usize| {
        glyphs
            .iter()
            .find(|g| {
                is_outline(g)
                    && g.size().x >= cw
                    && g.pos().y >= row as f32 * cell_h
                    && g.pos().y < (row + 1) as f32 * cell_h
            })
            .map(|g| g.size())
    };
    let a = icon(0).expect("icon on the `:` line");
    let b = icon(1).expect("icon on the `` line");
    assert_eq!(a, b, "icon quad size must not change with the surrounding text");
}

#[test]
fn triple_click_line_bounds_are_absolute_across_scrollback() {
    let mut screen = CellScreen::new(Grid::new(10, 0));
    screen.set_rows(3);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, b"one\ntwo\nthree\n");
    let mut term = test_term(screen, U16Vec2::new(10, 3), glam::Vec2::new(8.0, 16.0), true);
    // Simulate three archived scrollback lines ahead of the in-memory ring.
    term.0.ext.scrollback.archive.line_count = 3;

    // Archived rows are single-row logical lines at their absolute index.
    assert_eq!(term.semantic_line_bounds(0), (0, 1));
    assert_eq!(term.semantic_line_bounds(2), (2, 3));
    // In-memory rows are offset by the archived count.
    assert_eq!(term.semantic_line_bounds(3), (3, 4));
    assert_eq!(term.semantic_line_bounds(4), (4, 5));
}

#[test]
fn double_click_word_bounds_work_on_archived_lines() {
    let screen = CellScreen::new(Grid::new(10, 0));
    let mut term = test_term(screen, U16Vec2::new(10, 2), glam::Vec2::new(8.0, 16.0), true);
    term.0.ext.scrollback.archive.db.as_mut().unwrap().insert(0, "hello world").unwrap();
    term.0.ext.scrollback.archive.line_count = 1;

    // Click on 'l', col 2 and on 'o', col 7 inside "hello world".
    assert_eq!(term.semantic_word_bounds(2, 0), Some((0, 4)));
    assert_eq!(term.semantic_word_bounds(7, 0), Some((6, 10)));
}

/// Right-column braille dot, `⠸`, U+2838, has a large left bearing, so its
/// ink origin is ~10px into the cell. The color pass must map it back to its
/// own cell: `round, pos.x / cell_w` spilled it one cell right and re-colored
/// it with the neighbour's default fg, near-black.
#[test]
fn right_column_braille_dot_keeps_its_own_fg() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // pi's loading line: accent spinner + muted "Working".
    let seq = "\x1b[38;2;167;152;215m⠸\x1b[39m \x1b[38;2;157;165;169mWorking\x1b[39m";
    parser.advance(&mut state, seq.as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    // The spinner is the glyph whose ink starts in the first cell; its
    // large left bearing, right-column braille must not spill it right.
    let spinner = glyphs.iter().find(|g| is_outline(g) && g.pos().x < cw).expect("spinner glyph");
    assert_eq!(glyph(spinner).color, 0xa798_d7ff, "⠸ must keep the accent fg");
    // The message glyphs start past the space cell and carry the muted fg.
    let message =
        glyphs.iter().find(|g| is_outline(g) && g.pos().x >= cw * 2.0).expect("message glyph");
    assert_eq!(glyph(message).color, 0x9da5_a9ff, "Working must keep the muted fg");
}

/// Color pass maps mask glyphs by their pen, `pos.x - bearing_x`. A
/// normal text glyph with a small bearing and one in a later column must
/// each resolve to their own cell's fg, not the neighbour's.
#[test]
fn mask_glyph_color_maps_by_its_own_cell() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // "ab" with accent on 'a' and muted on 'b'.
    parser.advance(
        &mut state,
        "\x1b[38;2;167;152;215ma\x1b[39m\x1b[38;2;157;165;169mb\x1b[39m".as_bytes(),
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let mut masks = glyphs.iter().filter(|g| is_outline(g)).map(|g| (g.pos().x, glyph(g).color));
    let a = masks.next().expect("'a' glyph");
    let b = masks.next().expect("'b' glyph");
    assert_eq!(a.1, 0xa798_d7ff, "'a' must be accent");
    assert_eq!(b.1, 0x9da5_a9ff, "'b' must be muted");
    assert!(b.0 > a.0, "'b' must be to the right of 'a'");
}

/// Pi loader's full 10-frame braille spinner.
///
/// Every frame keeps its own accent fg, including the right-column-only `⠸`
/// whose large left bearing previously spilled it one cell right into the
/// neighbour's default fg.
#[test]
fn spinner_frames_keep_their_own_fg() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    for frame in frames {
        let mut state = CellScreen::new(Grid::new(80, 0));
        state.set_rows(3);
        state.set_cell_size(cw as usize, cell_h as usize);
        let mut parser = vtty::Parser::new();
        let seq = format!("\x1b[38;2;167;152;215m{frame}\x1b[39m");
        parser.advance(&mut state, seq.as_bytes());
        state.flush();

        let mut ct = test_term(state, U16Vec2::new(80, 3), glam::Vec2::new(cw, cell_h), true);
        let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
        let spinner = glyphs.iter().find(|g| is_outline(g)).expect("spinner glyph");
        assert_eq!(glyph(spinner).color, 0xa798_d7ff, "{frame} must keep the accent fg");
    }
}

/// Right-column-only frame, `⠸`, dots 4,5,6, rasterizes as three dot
/// bands: top, middle, bottom, not a solid column. The glyph's `bearing_x`
/// must also be large, no left-column ink, which is what re-anchors the
/// color pass back to its own cell.
#[test]
fn right_column_braille_dot_rasterizes_three_dots() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(3);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "⠸".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 3), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let glyph = glyphs.iter().find(|g| is_outline(g)).map(glyph).expect("⠸ glyph");

    // The glyph's cell column is stored explicitly, so the color pass
    // re-anchors to cell 0 regardless of the ink origin.
    assert_eq!(glyph.cell_col, 0, "⠸ must belong to cell 0");

    // Atlas coverage: three dot bands in the slot
    let res = Raster::shared().resources();
    let res = res.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let pages = res.pixmaps().expect("atlas pages");
    let page = &pages[glyph.page_index as usize];
    let data = page.data_as_u8_slice();
    let pw = page.width() as usize;
    let ink = |x: usize, y: usize| {
        let px = (glyph.atlas_pos.y as usize + y) * pw + glyph.atlas_pos.x as usize + x;
        data[px * 4 + 3] > 0
    };
    // Count non-empty horizontal bands, consecutive rows with any ink.
    let mut bands = 0_usize;
    let mut in_band = false;
    for y in 0..glyph.atlas_size.y as usize {
        let any = (0..glyph.atlas_size.x as usize).any(|x| ink(x, y));
        if any && !in_band {
            bands += 1;
        }
        in_band = any;
    }
    assert_eq!(bands, 3, "⠸ must rasterize dots 4,5,6 as three bands, got {bands}");
}

#[test]
fn htop_memory_bar_first_pipe_is_green() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(8);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // Real htop memory bar: green `||` then magenta `|||||`.
    parser.advance(
        &mut state,
        include_bytes!("../../../../crates/replay/tests/fixtures/apps/htop/memory-bar.stdout"),
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 8), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    // Bar `|` glyphs are narrow; text glyphs, `Mem[` are cell-wide.
    let bars: Vec<_> =
        glyphs.iter().filter(|g| is_outline(g) && g.size().x < 6.0 && g.size().y > 0.0).collect();
    assert!(bars.len() >= 7, "expected Mem bar | glyphs, got {}", bars.len());
    assert_eq!(glyph(bars[0]).color, glyph(bars[1]).color, "first two bars are green");
    assert_ne!(glyph(bars[0]).color, glyph(bars[2]).color, "third bar is magenta");
    assert_eq!(glyph(bars[2]).color, glyph(bars[3]).color);
    assert_eq!(glyph(bars[2]).color, glyph(bars[4]).color);
    assert_eq!(glyph(bars[2]).color, glyph(bars[5]).color);
    assert_eq!(glyph(bars[2]).color, glyph(bars[6]).color);
}

#[test]
fn htop_cpu_bar_first_pipe_is_green() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // Real htop CPU bar: green `|`, red `|`, then red `25.8%`.
    parser.advance(
        &mut state,
        include_bytes!("../../../../crates/replay/tests/fixtures/apps/htop/cpu-bar.stdout"),
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bars: Vec<_> =
        glyphs.iter().filter(|g| is_outline(g) && g.size().x < 6.0 && g.size().y > 0.0).collect();
    assert!(bars.len() >= 2, "expected two CPU bar pipes");
    assert_eq!(glyph(bars[0]).color, 0x66_80_0b_ff, "first CPU bar pipe must be green");
    assert_eq!(glyph(bars[1]).color, 0xaf_30_29_ff, "second CPU bar pipe must be red");
}
