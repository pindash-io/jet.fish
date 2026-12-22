// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Thai, Thonburi layout: the composed `ทำ` cluster, width model, and the
//! cursor isolation must not split a `SpacingMark` from its base.

use super::*;

pub(super) const THAI: &str = "ฉันกินกระจกได้ แต่มันไม่ทำให้ฉันเจ็บ";

/// Glyph shapes: `(cell_col, atlas_size)`.
type Shapes = Vec<(u32, U16Vec2)>;

/// Registers Thonburi if the system ships it. `false` means "skip".
fn register_thonburi() -> bool {
    register_font("Thonburi")
}

/// Renders the prompt + Thai text with the cursor at `col`, returning the
/// glyphs' `(cell_col, atlas_size)` and the cursor block x.
fn thai_render(cursor_col: usize, focused: bool) -> Option<(Shapes, Option<f32>)> {
    if !register_thonburi() {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, format!("❯ {THAI}").as_bytes());
    state.flush();
    let end = state.cursor_col();
    let left = end.saturating_sub(cursor_col);
    if left > 0 {
        parser.advance(&mut state, format!("\x1b[{left}D").as_bytes());
    }
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), focused);
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let shapes =
        glyphs.iter().filter_map(|p| p.glyph()).map(|g| (g.cell_col, g.atlas_size)).collect();
    let cursor = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .map(|g| path(g).pos.x);
    Some((shapes, cursor))
}

/// The width model is write-time truth: 36 chars: 27 cells, the nine vowel /
/// tone marks are zero-width.
#[test]
fn thai_width_model_is_27_cells() {
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, THAI.as_bytes());
    screen.flush();
    assert_eq!(screen.cursor_col(), 27, "cursor must land after 27 cells");
}

/// A reverse-video selection on just the trailing `ำ` cell of the composed `ทำ`,
/// a two-cell ligature must still highlight the whole glyph, not the
/// trailing cell's mono-grid extent.
#[test]
fn thai_reverse_video_on_the_trailing_cell_covers_the_whole_glyph() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let (cw, cell_h) = test_font().expect("test font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // Reverse-video only the `ำ`, the ligature's trailing cell.
    parser.advance(&mut state, "❯ ท\x1b[7mำ\x1b[27m".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("the reverse-video bg rect");
    let ligature = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| !g.mono && g.packed_end - g.pos.x >= cw * 1.5)
        .expect("the two-cell ทำ ligature");
    // The `ทำ` ligature's packed ink sits left of its cell grid, so the
    // reverse-video background pins to the cell grid, col 3 and lines up
    // with the cursor, not the ligature's packed extent.
    // The selection background matches the ligature's packed extent: the
    // trailing cell shares the whole glyph's ink left and advance right.
    assert_eq!(ligature.cell_col as f32, 2.0);
    assert!(
        (path(bg).pos.x - ligature.pos.x).abs() <= 1.0,
        "the trailing cell's highlight must start at the ligature's ink {}",
        ligature.pos.x,
    );
    assert!(
        (path(bg).pos.x + path(bg).size.x - ligature.packed_end).abs() <= 1.0,
        "the trailing cell's highlight must end at the ligature's advance {}",
        ligature.packed_end,
    );
}

/// Moving the cursor through the text must not break the composed `ทำ`,
/// `ท` + `ำ` cluster: the glyph count and sizes stay identical at every cell.
#[test]
fn thai_cursor_does_not_break_the_sara_am_cluster() {
    let _g = atlas_guard();
    let Some((mut base, _)) = thai_render(2, false) else {
        return;
    };
    base.sort_by_key(|&(c, s)| (c, s.x, s.y));
    for col in 3..=29 {
        let Some((mut shapes, _)) = thai_render(col, false) else {
            return;
        };
        assert_eq!(shapes.len(), base.len(), "cursor at col {col} must not change the glyph count");
        shapes.sort_by_key(|&(c, s)| (c, s.x, s.y));
        assert_eq!(shapes, base, "cursor at col {col} must not change the glyph shapes");
    }
}

/// The block cursor past the text hugs the packed advance, not the cell grid.
#[test]
fn thai_cursor_past_the_text_hugs_the_packed_end() {
    let _g = atlas_guard();
    let Some((_, Some(x))) = thai_render(29, true) else {
        return;
    };
    assert!(
        x < 29.0 * 17.0 - 5.0,
        "cursor past the text must hug the packed advance (x={x}, grid={})",
        29.0 * 17.0,
    );
}

/// Renders `❯ {text}` in the alt screen with `rv`, a byte range in reverse
/// video, a TUI cursor, returning the outline glyphs' `(cell_col, pos.x,
/// size.x)`.
fn thai_render_text_rv(text: &str, rv: Option<(usize, usize)>) -> Option<Vec<(u32, f32, f32)>> {
    if !register_thonburi() {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let bytes = match rv {
        Some((s, e)) => format!("❯ {}\x1b[7m{}\x1b[27m{}", &text[..s], &text[s..e], &text[e..],),
        None => format!("❯ {text}"),
    };
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, bytes.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    Some(outline_shapes(&glyphs))
}

fn thai_render_rv(rv: Option<(usize, usize)>) -> Option<Vec<(u32, f32, f32)>> {
    thai_render_text_rv(THAI, rv)
}

/// Renders `❯ {text}` with `rv`, a byte range in Pi's explicit reverse
/// color, `SGR` 38;2/48;2, returning the outline glyphs' `(cell_col, pos.x,
/// size.x)`.
fn thai_render_text_color(text: &str, rv: Option<(usize, usize)>) -> Option<Vec<(u32, f32, f32)>> {
    if !register_thonburi() {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let bytes = match rv {
        Some((s, e)) => format!(
            "❯ {}\x1b[38;2;255;252;240;48;2;16;15;15m{}\x1b[0;39;49m{}",
            &text[..s],
            &text[s..e],
            &text[e..],
        ),
        None => format!("❯ {text}"),
    };
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, bytes.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    Some(outline_shapes(&glyphs))
}

/// A reverse-video cursor on the composed `ทำ`, `ท` + `ำ`, one grapheme cluster
/// via `GB9a`, must not split the ligature: the glyphs stay identical to the
/// plain run, no dangling full-cell `ำ` and no desynced following text.
#[test]
fn thai_reverse_video_keeps_the_sara_am_ligature() {
    let _g = atlas_guard();
    let Some(plain) = thai_render_rv(None) else {
        return;
    };
    let make = THAI.find("ทำ").unwrap();
    let tho = "ท".len();
    for rv in [
        // The whole cluster, and just the base cell, the mark follows.
        Some((make, make + "ทำ".len())),
        Some((make, make + tho)),
    ] {
        let Some(glyphs) = thai_render_rv(rv) else {
            return;
        };
        assert_eq!(
            glyphs.len(),
            plain.len(),
            "reverse video {rv:?} must not change the glyph count"
        );
        assert_eq!(glyphs, plain, "reverse video {rv:?} must not change the glyph shapes");
    }
}

/// The decomposed `ท` + `ํ` + `า`, NIKHAHIT + SARA AA, as typed, rather than
/// the precomposed `ำ`, must also survive a reverse-video cursor.
#[test]
fn thai_reverse_video_keeps_the_decomposed_sara_aa() {
    let _g = atlas_guard();
    let text = THAI.replace("ทำ", "ท\u{0E4D}\u{0E32}");
    let Some(plain) = thai_render_text_rv(&text, None) else {
        return;
    };
    // The reverse-video cursor lands on the `ท`+NIKHAHIT cell; SARA AA follows.
    let make = text.find("ท").unwrap();
    let tho_nikhahit = "ท\u{0E4D}".len();
    let Some(glyphs) = thai_render_text_rv(&text, Some((make, make + tho_nikhahit))) else {
        return;
    };
    assert_eq!(
        glyphs.len(),
        plain.len(),
        "reverse video on the base cell must not change the glyph count"
    );
    assert_eq!(glyphs, plain, "reverse video on the base cell must not change the glyph shapes");
}

/// Pi's selection highlights a byte range in an explicit reverse color, and
/// a single-cell highlight may land on the base of a combining-mark cluster,
/// `ฉ` + `ั`, `ก` + `ิ` or the decomposed `ท` + `ํ` + `า`. Each per-char highlight must
/// keep the glyphs identical to the plain run: a style-split run must not
/// under-count its chars and shift the following cells.
#[test]
fn thai_reverse_video_per_char_keeps_the_layout() {
    let _g = atlas_guard();
    let text = THAI.replace("ทำ", "ท\u{0E4D}\u{0E32}");
    let Some(plain) = thai_render_text_color(&text, None) else {
        return;
    };
    for (i, ch) in text.char_indices() {
        let Some(glyphs) = thai_render_text_color(&text, Some((i, i + ch.len_utf8()))) else {
            return;
        };
        assert_eq!(
            glyphs.len(),
            plain.len(),
            "highlighting {ch:?} (byte {i}) must not change the glyph count"
        );
        assert_eq!(
            glyphs, plain,
            "highlighting {ch:?} (byte {i}) must not change the glyph shapes"
        );
    }
}

/// A row-wide block background, Pi pads its block to the full width with
/// spaces, then applies the bg to the whole padded line, must reach the pane's
/// right edge: the trailing padding cells sit on the mono grid, so the bg rect
/// must not stop at the packed text's end.
#[test]
fn thai_block_background_reaches_the_pane_edge() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let text = THAI.replace("ทำ", "ท\u{0E4D}\u{0E32}");
    let (cw, cell_h) = test_font().unwrap();
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let bytes = format!(
        "❯ \x1b[38;2;255;252;240;48;2;16;15;15m{text}                                                                   \x1b[0;39;49m"
    );
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, bytes.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter(|p| is_solid(p))
        .find(|p| path(p).size.y >= cell_h - 1.0 && path(p).size.x > cell_h)
        .map(|p| (path(p).pos.x, path(p).size.x))
        .expect("the block bg rect");
    assert!(
        (bg.0 + bg.1 - 80.0 * cw).abs() <= 1.0,
        "the block bg must reach the 80-cell mono grid (bg end {}, grid {})",
        bg.0 + bg.1,
        80.0 * cw,
    );
}

/// The `ให้`, `ห` and `ฉัน`, `ฉ` cells must shape as separate glyphs: the shaper
/// must not merge them into a bogus two-cell cluster. The `ทำ` cluster itself
/// is one two-cell ligature whose advance is its full cell span.
#[test]
fn thai_give_and_chan_cells_shape_separately() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let (cw, cell_h) = test_font().expect("font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, "❯ ทำให้ฉันเจ็บ".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();

    // The `ทำ` cluster is one ligature spanning two cells, advance ~2*cw.
    let ligature = outline
        .iter()
        .find(|g| g.packed_end - g.pos.x >= cw * 1.5)
        .expect("the two-cell ทำ ligature");
    assert_eq!(ligature.cell_col, 2, "the ทำ ligature leads at cell 2");

    // The following `ห` and `ฉ` are separate one-cell glyphs, not a merged
    // two-cell glyph.
    let cols: Vec<u32> = outline.iter().map(|g| g.cell_col).collect();
    assert!(
        cols.contains(&4) && cols.contains(&5),
        "ห and ฉ must be separate glyphs, got cell_cols {cols:?}"
    );
}

/// A reverse-video cell whose glyph has a positive bearing matches the
/// glyph's ink left edge, not the cell grid.
#[test]
fn thai_reverse_video_bg_left_matches_the_glyph_ink() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let (cw, cell_h) = test_font().expect("test font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, "❯ \x1b[7mติ\x1b[27m".as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("the reverse-video bg rect");
    let ink = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.cell_col == 2)
        .expect("the glyph at cell 2");
    assert!(
        (path(bg).pos.x - ink.pos.x).abs() <= 1.0,
        "the bg left must match the glyph ink ({}), got {}",
        ink.pos.x,
        path(bg).pos.x,
    );
}

/// A reverse-video cell on a packed, proportional glyph must match the
/// glyph's packed extent, ink left edge, advance right edge.
#[test]
fn thai_reverse_video_on_a_packed_glyph_matches_the_ink() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let (cw, cell_h) = test_font().expect("test font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // Reverse-video only the `ไ` of `ไม่`, a packed 1-cell glyph at cell 18.
    parser.advance(
        &mut state,
        format!("❯ {}\x1b[7m{}\x1b[27m{}", &THAI[..61], "ไ", &THAI[64..]).as_bytes(),
    );
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("the reverse-video bg rect");
    let glyph = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .find(|g| g.cell_col == 18)
        .expect("the packed ไ glyph");
    assert!(
        (path(bg).pos.x - (glyph.packed_end - glyph.advance)).abs() <= 1.0,
        "the bg left must match the glyph advance origin ({})",
        glyph.packed_end - glyph.advance,
    );
    assert!(
        (path(bg).pos.x + path(bg).size.x - glyph.packed_end).abs() <= 1.0,
        "the bg right must match the glyph advance ({})",
        glyph.packed_end,
    );
}

/// A reverse-video cell on the `ใ`, a glyph with a 2px left bearing must start
/// at its advance origin, `packed_end - advance`, not its ink: starting at
/// the ink would leave a 2px gap after the preceding `ทำ`.
#[test]
fn thai_reverse_video_on_sara_ai_starts_at_the_advance_origin() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let (cw, cell_h) = test_font().expect("test font");
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // Reverse-video only the `ใ` of `ทำให้`.
    parser.advance(
        &mut state,
        format!("❯ {}\x1b[7m{}\x1b[27m{}", &THAI[..76], "ใ", &THAI[79..]).as_bytes(),
    );
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let bg = glyphs
        .iter()
        .filter(|g| is_solid(g))
        .find(|g| path(g).size.y >= cell_h - 1.0)
        .expect("the reverse-video bg rect");
    let glyph =
        glyphs.iter().filter_map(|p| p.glyph()).find(|g| g.cell_col == 22).expect("the ใ glyph");
    assert!(
        (path(bg).pos.x - (glyph.packed_end - glyph.advance)).abs() <= 1.0,
        "the bg left must start at the advance origin ({}), not the ink ({})",
        glyph.packed_end - glyph.advance,
        glyph.pos.x,
    );
}

/// A cursor on the `ทำ` ligature's lead cell stays one cell wide, 17px, not
/// the whole 34px ligature: the block follows the terminal's cell cursor.
#[test]
fn thai_cursor_on_the_ligatures_lead_cell_stays_one_cell() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, format!("❯ {THAI}").as_bytes());
    state.flush();
    let end = state.cursor_col();
    let left = end.saturating_sub(20);
    if left > 0 {
        parser.advance(&mut state, format!("\x1b[{left}D").as_bytes());
    }
    state.flush();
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
    let w = path(cursor).size.x;
    assert!(
        (w - cw).abs() <= 1.0,
        "cursor on the ทำ lead cell must stay one cell ({}), got {w}",
        cw,
    );
}

/// A cursor on the `ทำ` ligature's trailing `ำ` cell sits at the packed pen
/// between the two cells, the lead origin plus one cell slice of the ligature's
/// advance, not the ligature's lead or the mono grid.
#[test]
fn thai_cursor_on_the_trailing_cell_sits_at_the_packed_pen() {
    let _g = atlas_guard();
    if !register_thonburi() {
        return;
    }
    let (cw, cell_h) = test_font().expect("font");
    let Some((_, Some(x))) = thai_render(21, true) else {
        return;
    };
    // The `ทำ` ligature's lead cell is 20; cell 21 is one cell slice into its
    // advance.
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, format!("❯ {THAI}").as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let lig = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| !g.mono && g.cell_col == 20)
        .min_by(|a, b| a.pos.x.total_cmp(&b.pos.x))
        .expect("the ทำ ligature");
    let cells = (lig.advance / cw).round().max(1.0);
    let expected = lig.packed_end - lig.advance + lig.advance / cells;
    assert!(
        (x - expected).abs() <= 1.0,
        "cursor on the ทำ trailing cell must sit at the packed pen ({expected}), got {x}",
    );
}
