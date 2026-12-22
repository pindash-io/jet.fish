// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Tibetan, Kailasa layout: cell-width model, packed tsheg, box-drawing
//! borders, and the cursor isolation over a proportional fallback run.

use jetfish_text::{FontManager, Raster};

use super::*;

const TIBETAN: &str = "ཤེལ་སྒོ་ཟ་ནས་ང་ན་གི་མ་རེད།";

/// Glyph shapes: `(cell_col, atlas_size)`.
type Shapes = Vec<(u32, U16Vec2)>;

/// Registers Kailasa if the system ships it. `false` means "skip these tests".
fn register_kailasa() -> bool {
    register_font("Kailasa")
}

/// Shapes + rasterizes `input` with Kailasa, returning `(cell_w, glyphs)`.
fn tibetan_glyphs(input: &[u8]) -> Option<(f32, Vec<Primitive>)> {
    if !register_kailasa() {
        return None;
    }
    let screen = type_test_screen(input);
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);

    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h = FontManager::measure_natural_line_height(Some("Kailasa"), 28.0);
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut FontManager::shared().context(),
        &mut layout_cx,
        &text,
        (0, text.len()),
        &spans,
        jetfish_geometry::Font {
            size: 14.0,
            scale_factor: 2.0,
            family: Some("Kailasa".into()),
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
    layout.break_all_lines(Some(4000.0));
    let cell_w = FontManager::font_data("Kailasa")
        .map(|blob| FontManager::monospace_advance(blob.as_ref(), 28.0).ceil())?;
    let res = Raster::shared().resources();
    let _ = jetfish_layout::rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        true,
        f32::MIN,
        f32::MAX,
        cell_w,
        &text,
    );
    let _ = Raster::shared().drain(1);
    let (glyphs, _) = jetfish_layout::rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        false,
        f32::MIN,
        f32::MAX,
        cell_w,
        &text,
    )
    .ok()?;
    Some((cell_w, glyphs))
}

/// Renders `text` in the main or alt screen with the cursor at `col`, returning
/// the cell height and the resolved primitives, glyphs + cursor block.
fn tibetan_render_full(
    text: &str,
    col: usize,
    alt: bool,
    focused: bool,
) -> Option<(f32, Arc<Vec<Primitive>>)> {
    if !register_kailasa() {
        return None;
    }
    let (cw, cell_h) = test_font().expect("font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    if alt {
        parser.advance(&mut state, b"\x1b[?1049h");
    }
    parser.advance(&mut state, text.as_bytes());
    state.flush();
    let end = state.cursor_col();
    let left = end.saturating_sub(col);
    if left > 0 {
        // `CSI 0 D` defaults to 1, so only emit the move when it is non-zero.
        parser.advance(&mut state, format!("\x1b[{left}D").as_bytes());
    }
    state.flush();
    assert_eq!(state.cursor_col(), col, "cursor moved to column {col}");

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), focused);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    Some((cell_h, glyphs))
}

/// Renders `text` in the main or alt screen with the cursor at `col`,
/// returning the glyphs' `(cell_col, atlas_size)` and the cursor block x.
fn tibetan_render(
    text: &str,
    col: usize,
    alt: bool,
    focused: bool,
) -> Option<(Shapes, Option<f32>)> {
    let (cell_h, glyphs) = tibetan_render_full(text, col, alt, focused)?;
    let shapes =
        glyphs.iter().filter_map(|p| p.glyph()).map(|g| (g.cell_col, g.atlas_size)).collect();
    let cursor = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x);
    Some((shapes, cursor))
}

/// The width model is the write-time truth: 26 chars: 21 cells, the five
/// vowel/subjoined marks are zero-width, bases/tsheg/shad are one.
#[test]
fn tibetan_width_model_is_21_cells() {
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, TIBETAN.as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let total: usize = cells.cells.iter().map(|c| c.width() as usize).sum();
    assert_eq!(screen.cursor_col(), 21, "cursor must land after 21 cells");
    assert_eq!(total, 21, "the visible row must be 21 cells");
}

/// The width model is screen-agnostic: the alt screen, Pi/Tmux/Herdr must
/// also land the cursor after 21 cells.
#[test]
fn tibetan_width_model_is_21_cells_in_alt() {
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(25);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049h");
    parser.advance(&mut screen, TIBETAN.as_bytes());
    screen.flush();
    assert!(screen.is_alt(), "the screen must be in alt mode");
    assert_eq!(screen.cursor_col(), 21, "alt cursor must land after 21 cells");
    let cells = screen.visible_cells_at(0);
    let total: usize = cells.cells.iter().map(|c| c.width() as usize).sum();
    assert_eq!(total, 21, "the alt visible row must be 21 cells");
}

/// The tsheg before `མ` keeps its own cell in the grid, but renders at its
/// narrow natural advance: the quads are adjacent, not a full 1-cell, 17px
/// apart with a half-cell blank space.
#[test]
fn tibetan_tsheg_sits_before_next_base() {
    let _g = atlas_guard();
    let Some((cell_w, glyphs)) = tibetan_glyphs(TIBETAN.as_bytes()) else {
        return;
    };
    // Outline glyphs in visual order; the tsheg is the narrow, w < 8 glyph
    // at cell 15, the `མ` is the wide glyph at cell 16.
    let tsheg = glyphs
        .iter()
        .filter_map(|g| g.glyph())
        .find(|g| g.is_outline() && g.cell_col == 15 && g.size.x < 8.0)
        .expect("tsheg at cell 15");
    let ma = glyphs
        .iter()
        .filter_map(|g| g.glyph())
        .find(|g| g.is_outline() && g.cell_col == 16)
        .expect("མ at cell 16");

    assert!(tsheg.pos.x < ma.pos.x, "tsheg must sit before མ");
    let gap = ma.pos.x - tsheg.pos.x;
    assert!(gap < cell_w, "tsheg→མ must be a tight proportional gap, got {gap}",);
}

/// A box-drawing border after a proportional run stays on the cell grid, so
/// table columns rejoin instead of drifting left by the fallback's shorter
/// advances.
#[test]
fn tibetan_box_border_stays_on_grid() {
    let _g = atlas_guard();
    let Some((cell_w, glyphs)) = tibetan_glyphs("│ཤེ│".as_bytes()) else {
        return;
    };
    // The two `│` borders sit at cells 0 and 2; their quad gap must stay
    // `2 × cell_w`, the second is not dragged left by `ཤེ`'s narrower advance.
    let mut borders =
        glyphs.iter().filter_map(|g| g.glyph()).filter(|g| g.is_outline() && g.size.x < 8.0);
    let first = borders.next().expect("opening │ at cell 0");
    let second = borders.next().expect("closing │ at cell 2");
    let gap = second.pos.x - first.pos.x;
    assert!(
        (gap - 2.0 * cell_w).abs() <= 1.0,
        "closing │ must sit 2 cells from the opening │, got gap={gap}",
    );
}

/// A cursor moved onto the start of a proportional run pins to its own cell;
/// it must not jump to the run's tight ink end.
#[test]
fn tibetan_cursor_at_run_start_pins_to_cell() {
    let _g = atlas_guard();
    let Some((_, Some(x))) = tibetan_render(TIBETAN, 0, false, true) else {
        return;
    };
    assert!(x.abs() <= 1.0, "cursor at the run start must sit at cell 0, got x={x}",);
}

/// Moving the cursor through the packed run moves the block monotonically
/// forward and returns it monotonically backward.
#[test]
fn tibetan_cursor_moves_forward_then_backward() {
    let _g = atlas_guard();
    let mut xs = Vec::new();
    for col in 0..=20 {
        let Some((_, Some(x))) = tibetan_render(TIBETAN, col, false, true) else {
            return;
        };
        xs.push(x);
    }
    for w in xs.windows(2) {
        assert!(w[0] < w[1], "forward move must be monotonic: {xs:?}");
    }
    for (col, &forward) in xs.iter().enumerate().rev() {
        let Some((_, Some(back))) = tibetan_render(TIBETAN, col, false, true) else {
            return;
        };
        assert!(
            (back - forward).abs() <= 1.0,
            "backward move must return to cell {col}: {forward} -> {back}"
        );
    }
}

/// The same monotonic forward/backward behavior through the alt-screen path.
#[test]
fn tibetan_cursor_moves_forward_then_backward_in_alt() {
    let _g = atlas_guard();
    let mut xs = Vec::new();
    for col in 0..=20 {
        let Some((_, Some(x))) = tibetan_render(TIBETAN, col, true, true) else {
            return;
        };
        xs.push(x);
    }
    for w in xs.windows(2) {
        assert!(w[0] < w[1], "alt forward move must be monotonic: {xs:?}");
    }
}

/// A block cursor on a glyph pins its left edge to the glyph's advance
/// origin but stays one cell wide, matching the terminal's cell cursor.
#[test]
fn tibetan_cursor_block_hugs_the_glyph_ink() {
    let _g = atlas_guard();
    let Some((cell_h, glyphs)) = tibetan_render_full(TIBETAN, 4, false, true) else {
        return;
    };
    let cursor = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("cursor block");
    let at = glyphs
        .iter()
        .filter_map(|g| g.glyph())
        .filter(|g| !g.mono && g.cell_col == 4)
        .min_by(|a, b| a.pos.x.total_cmp(&b.pos.x))
        .expect("glyph at column 4");
    let block_x = path(cursor).pos.x;
    let block_w = path(cursor).size.x;
    assert!(
        (block_x - (at.packed_end - at.advance)).abs() <= 1.0,
        "cursor left edge ({}) must match the glyph advance origin ({})",
        block_x,
        at.packed_end - at.advance,
    );
    assert!(block_w <= 17.0 + 1.0, "cursor must stay one cell wide, got {block_w}",);
}

/// A reverse-video cell over a base + centered mark must keep the base's
/// packed left edge: the mark's centered pos.x must not overwrite the cell
/// boundary, or a selection starting on that cell shifts right.
#[test]
fn tibetan_mark_does_not_overwrite_the_cell_boundary() {
    let _g = atlas_guard();
    if !register_kailasa() {
        return;
    }
    let (cw, cell_h) = test_font().unwrap();
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // `ཤེ`, `ཤ` base + `ེ` mark with the reverse video on the base's cell.
    parser.advance(&mut state, b"\x1b[7m\xe0\xbd\xa4\xe0\xbd\xba\x1b[27m");
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let base = glyphs.iter().filter_map(|p| p.glyph()).find(|g| !g.mono).expect("the ཤ base");
    let bg = glyphs
        .iter()
        .filter(|p| is_solid(p))
        .find(|p| path(p).size.y >= cell_h - 1.0)
        .expect("the reverse-video bg rect");
    assert!(
        (path(bg).pos.x - base.pos.x).abs() <= 1.0,
        "the bg must start at the base's left edge ({}), not the mark's center",
        base.pos.x,
    );
}

/// Renders the Tibetan text followed by a reverse-video space, a TUI cursor
/// and returns the bg block's x. `None` when the fonts are unavailable.
fn tibetan_reverse_video_x(alt: bool) -> Option<f32> {
    if !register_kailasa() {
        return None;
    }
    let (cw, cell_h) = test_font().expect("font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    if alt {
        parser.advance(&mut state, b"\x1b[?1049h");
    }
    parser.advance(&mut state, TIBETAN.as_bytes());
    parser.advance(&mut state, b"\x1b[7m \x1b[27m");
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x)
}

/// A reverse-video space after the packed Tibetan run hugs the packed ink.
#[test]
fn tibetan_reverse_video_cursor_hugs_the_packed_text() {
    let _g = atlas_guard();
    let Some(x) = tibetan_reverse_video_x(false) else {
        return;
    };
    assert!(x < 300.0, "reverse-video cursor must hug the packed text (x={x}, grid=357)");
}

/// Same as the main screen, through the alt-screen path, Pi/Tmux/Herdr.
#[test]
fn tibetan_reverse_video_cursor_hugs_the_packed_text_in_alt() {
    let _g = atlas_guard();
    let Some(x) = tibetan_reverse_video_x(true) else {
        return;
    };
    assert!(x < 300.0, "alt reverse-video cursor must hug the packed text (x={x}, grid=357)");
}

/// A reverse-video selection over the packed text ends at the last glyph's
/// advance, matching the glyph extent and the cursor. Replays the same bytes
/// as the `langs/tibetan/selection.stdout` replay fixture.
#[test]
fn tibetan_reverse_video_selection_ends_at_the_advance() {
    let _g = atlas_guard();
    if !register_kailasa() {
        return;
    }
    let (cw, cell_h) = test_font().expect("test font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../replay/tests/fixtures/langs/tibetan/selection.stdout"
    ))
    .expect("the selection fixture");
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, &bytes);
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("the reverse-video bg rect");
    let right = path(bg).pos.x + path(bg).size.x;
    let last = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| !g.mono)
        .max_by(|a, b| a.cell_col.cmp(&b.cell_col))
        .expect("the last spacing glyph");
    assert!(
        (right - last.packed_end).abs() <= 1.0,
        "selection bg right={right} must end at the glyph advance {}",
        last.packed_end,
    );
}

/// The block cursor on a middle cell must sit on that cell's packed advance
/// origin, not the mono grid's `col * cell_w`: the packed run is shorter
/// than the cell grid, so a mono fallback would leave the cursor far to the
/// right of the glyph it covers.
#[test]
fn tibetan_cursor_on_a_middle_cell_uses_the_packed_x() {
    let _g = atlas_guard();
    for col in [8, 10, 12, 14, 16] {
        let Some((cell_h, glyphs)) = tibetan_render_full(TIBETAN, col, true, true) else {
            return;
        };
        let cursor_x = glyphs
            .iter()
            .filter(|g| is_solid(g))
            .find(|g| path(g).size.y >= cell_h - 1.0)
            .map(|g| path(g).pos.x)
            .expect("cursor block");
        let base_x = glyphs
            .iter()
            .filter_map(|p| p.glyph())
            .filter(|g| !g.mono && g.cell_col as usize == col)
            .map(|g| g.packed_end - g.advance)
            .min_by(f32::total_cmp)
            .expect("the packed glyph at the cursor cell");
        assert!(
            (cursor_x - base_x).abs() <= 1.0,
            "cursor at col {col} must use the packed origin ({base_x}), got {cursor_x}",
        );
    }
}

/// The block cursor past the packed run hugs the last glyph's packed end,
/// not the mono grid: the text is shorter than its cell span, so a grid
/// cursor would sit far right of the visible text.
#[test]
fn tibetan_cursor_past_the_text_hugs_the_packed_end() {
    let _g = atlas_guard();
    let Some((cell_h, glyphs)) = tibetan_render_full(TIBETAN, 21, true, true) else {
        return;
    };
    let cursor_x = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x)
        .expect("cursor block");
    let packed_end = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .map(|g| g.packed_end)
        .reduce(f32::max)
        .expect("the last glyph");
    assert!(
        (cursor_x - packed_end).abs() <= 1.0,
        "cursor past the text must hug the packed end ({packed_end}), got {cursor_x}",
    );
}

/// The reverse-video selection, the fish-style inline selection splits the
/// run into styled spans. The packed glyphs after the selected range must
/// keep their cell index so the cursor on a later middle cell still hugs the
/// packed ink rather than the mono grid.
#[test]
fn tibetan_cursor_after_a_selected_range_uses_the_packed_x() {
    let _g = atlas_guard();
    if !register_kailasa() {
        return;
    }
    let (cw, cell_h) = test_font().expect("font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, b"\xe2\x9d\xaf\x1b[C");
    // The text once, with the fish-style reverse-video on the middle slice,
    // `་སྒོ་ཟ་ན, the text's cols 2..=7`.
    parser.advance(&mut state, "\u{0f64}\u{0f7a}\u{0f63}".as_bytes()); // ཤེལ
    parser.advance(&mut state, b"\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m");
    parser.advance(
        &mut state,
        "\u{0f0b}\u{0f66}\u{0f92}\u{0f7c}\u{0f0b}\u{0f5f}\u{0f0b}\u{0f53}".as_bytes(),
    );
    parser.advance(&mut state, b"\x1b[m");
    parser.advance(&mut state, "\u{0f66}\u{0f0b}\u{0f44}\u{0f0b}\u{0f53}\u{0f0b}\u{0f42}\u{0f72}\u{0f0b}\u{0f58}\u{0f0b}\u{0f62}\u{0f7a}\u{0f51}\u{0f0d}".as_bytes());
    state.flush();
    // The cursor sits on a middle base after the selected range.
    let col = 14;
    let end = state.cursor_col();
    parser.advance(&mut state, format!("\x1b[{}D", end - col).as_bytes());
    state.flush();
    assert_eq!(state.cursor_col(), col);
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    // The cursor block is the last full-height solid rect, the reverse-video bg
    // rects precede it; the cursor's own solid draws on top of them.
    let cursor_x = glyphs
        .iter()
        .filter(|g| is_solid(g) && path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x)
        .next_back()
        .expect("cursor block");
    let base_x = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| !g.mono && g.cell_col as usize == col)
        .map(|g| g.packed_end - g.advance)
        .min_by(f32::total_cmp)
        .expect("the packed glyph at the cursor cell");
    assert!(
        (cursor_x - base_x).abs() <= 1.0,
        "cursor after the selected range must use the packed origin ({base_x}), got {cursor_x}",
    );
}

/// Every reverse-video slice length, the fish selection growing from its
/// anchor, must keep the packed glyphs' cell columns continuous. A gap makes
/// the cursor and selection fall back to the mono grid on the later cells.
#[test]
fn tibetan_selected_range_keeps_continuous_cells() {
    let _g = atlas_guard();
    if !register_kailasa() {
        return;
    }
    let (cw, cell_h) = test_font().expect("font");
    // The full text split at the fish selection anchor, `ལ` with a moving
    // active: the reverse-video slice grows from `ལ` to `end`.
    let prefix = "\u{0f64}\u{0f7a}"; // ཤེ
    let rv = "\u{0f63}\u{0f0b}\u{0f66}\u{0f92}\u{0f7c}\u{0f0b}\u{0f5f}\u{0f0b}\u{0f53}\u{0f66}\u{0f0b}\u{0f44}\u{0f0b}\u{0f53}"; // ལ་སྒོ་ཟ་ནས་ང་ན
    let suffix = "\u{0f0b}\u{0f42}\u{0f72}\u{0f0b}\u{0f58}\u{0f0b}\u{0f62}\u{0f7a}\u{0f51}\u{0f0d}"; // ་གི་མ་རེད།
    for rv_len in 1..=rv.chars().count() {
        let mut state = CellScreen::new(Grid::new(80, 0));
        state.set_rows(5);
        state.set_cell_size(cw as usize, cell_h as usize);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut state, b"\x1b[?1049h");
        parser.advance(&mut state, b"\xe2\x9d\xaf\x1b[C");
        parser.advance(&mut state, prefix.as_bytes());
        parser.advance(&mut state, b"\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m");
        let rv_part: String = rv.chars().take(rv_len).collect();
        parser.advance(&mut state, rv_part.as_bytes());
        parser.advance(&mut state, b"\x1b[m");
        let rest: String = rv.chars().skip(rv_len).chain(suffix.chars()).collect();
        parser.advance(&mut state, rest.as_bytes());
        state.flush();
        let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
        let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
        let mut prev = None;
        for g in glyphs.iter().filter_map(|p| p.glyph()) {
            if let Some(p) = prev {
                assert!(
                    g.cell_col >= p,
                    "rv_len={rv_len}: cell columns must stay continuous, saw {p} then {}",
                    g.cell_col
                );
            }
            prev = Some(g.cell_col);
        }
    }
}

/// The cursor, the fish selection's active cell splits the shaping run, so a
/// reverse-video slice followed by the cursor on each nearby cell must keep
/// the packed glyphs' cell columns continuous. A gap drops the cursor and
/// selection back to the mono grid on the cells after the cursor.
#[test]
fn tibetan_cursor_near_a_small_selection_keeps_continuous_cells() {
    let _g = atlas_guard();
    if !register_kailasa() {
        return;
    }
    let (cw, cell_h) = test_font().expect("font");
    // The fish selection anchored at `ས` with the active one cell past it: the
    // reverse-video is a single base, and the red text resumes immediately.
    let prefix =
        "\u{0f64}\u{0f7a}\u{0f63}\u{0f0b}\u{0f66}\u{0f92}\u{0f7c}\u{0f0b}\u{0f5f}\u{0f0b}\u{0f53}"; // ཤེལ་སྒོ་ཟ་ན
    let rv = "\u{0f66}"; // ས
    let suffix = "\u{0f0b}\u{0f44}\u{0f0b}\u{0f53}\u{0f0b}\u{0f42}\u{0f72}\u{0f0b}\u{0f58}\u{0f0b}\u{0f62}\u{0f7a}\u{0f51}\u{0f0d}"; // ་ང་ན་གི་མ་རེད།
    for col in [11, 12, 13] {
        let mut state = CellScreen::new(Grid::new(80, 0));
        state.set_rows(5);
        state.set_cell_size(cw as usize, cell_h as usize);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut state, b"\x1b[?1049h");
        parser.advance(&mut state, b"\x1b[32m\x1b[1m\xe2\x9d\xaf\x1b[C\x1b(B\x1b[m");
        parser.advance(&mut state, b"\x1b[91m");
        parser.advance(&mut state, prefix.as_bytes());
        parser.advance(&mut state, b"\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m");
        parser.advance(&mut state, rv.as_bytes());
        parser.advance(&mut state, b"\x1b[91m");
        parser.advance(&mut state, suffix.as_bytes());
        state.flush();
        let end = state.cursor_col();
        parser.advance(&mut state, format!("\x1b[{}D", end - col).as_bytes());
        state.flush();
        let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
        while !jetfish_globals::Phase::cursor_blink_on() {
            jetfish_globals::Phase::toggle_cursor_blink();
        }
        let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
        let mut prev = None;
        for g in glyphs.iter().filter_map(|p| p.glyph()) {
            if let Some(p) = prev {
                assert!(
                    g.cell_col >= p,
                    "cursor at col {col}: cell columns must stay continuous, saw {p} then {}",
                    g.cell_col
                );
            }
            prev = Some(g.cell_col);
        }
    }
}

/// A cursor past the packed text sits on a blank, space cell. The block must
/// span that monospace cell, not the space's 1px ink, a 2px sliver.
#[test]
fn tibetan_cursor_on_a_trailing_space_uses_the_full_cell() {
    let _g = atlas_guard();
    if !register_kailasa() {
        return;
    }
    let (cw, cell_h) = test_font().expect("font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, TIBETAN.as_bytes());
    parser.advance(&mut state, b" "); // a trailing blank cell
    state.flush();
    let end = state.cursor_col();
    let col = end.saturating_sub(1); // the trailing space
    parser.advance(&mut state, format!("\x1b[{}D", end - col).as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let cursor_w = glyphs
        .iter()
        .filter(|g| is_solid(g) && path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).size.x)
        .next_back()
        .expect("cursor block");
    assert!(
        cursor_w >= cw - 1.0,
        "cursor on a trailing space must span the cell ({cw}), not the space ink, got {cursor_w}"
    );
}
