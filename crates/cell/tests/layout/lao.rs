// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Lao, Lao Sangam MN layout: the packed fallback run and the cursor past
//! a trailing monospace dot.

use super::*;

pub(super) const LAO: &str = "ຂອ້ຍກິນແກ້ວໄດ້ໂດຍທີ່ມັນບໍ່ໄດ້ເຮັດໃຫ້ຂອ້ຍເຈັບ.";

/// Registers Lao Sangam MN; `false` means skip.
fn register_lao_sangam_mn() -> bool {
    register_font("Lao Sangam MN")
}

/// The cursor past a Lao run hugs the packed text end, not the mono grid.
#[test]
fn lao_cursor_past_the_text_hugs_the_packed_end() {
    let _g = atlas_guard();
    if !register_lao_sangam_mn() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, format!("❯ {LAO}").as_bytes());
    state.flush();
    let end = state.cursor_col();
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
    let x = path(cursor).pos.x;
    assert!(
        x < end as f32 * cw - 5.0,
        "cursor past the text must hug the packed end (x={x}, grid={})",
        end as f32 * cw,
    );
}

/// Renders the Lao source line, returning the outline glyphs.
fn lao_render_line(sel: Option<(usize, usize)>) -> Option<Vec<(u32, f32, f32)>> {
    if !register_lao_sangam_mn() {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let s = sel.unwrap_or((0, 0));
    let line = format!(
        "\x1b[38;2;59;120;194mconst\x1b[39m LAO: &\x1b[38;2;184;70;132mstr\x1b[39m = \x1b[38;2;104;130;16m\"{}{}\x1b[0;39;49m{}\"\x1b[39m;",
        &LAO[..s.0],
        &LAO[s.0..s.1],
        &LAO[s.1..],
    );
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, line.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    Some(
        glyphs
            .iter()
            .filter_map(|p| p.glyph())
            .filter(|g| g.is_outline() && !g.mono)
            .map(|g| (g.cell_col, g.pos.x, g.size.x))
            .collect(),
    )
}

/// A selection over the Lao string keeps glyph positions monotonic.
#[test]
fn lao_selection_in_the_source_line_keeps_the_layout() {
    let _g = atlas_guard();
    let Some(mut plain) = lao_render_line(None) else {
        return;
    };
    plain.sort_by_key(|g| (g.0, g.1.to_bits()));
    let bytes: Vec<usize> = LAO.char_indices().map(|(i, _)| i).collect();
    for &s in &bytes {
        for &e in &bytes {
            if e <= s {
                continue;
            }
            let Some(mut glyphs) = lao_render_line(Some((s, e))) else {
                return;
            };
            glyphs.sort_by_key(|g| (g.0, g.1.to_bits()));
            assert_eq!(glyphs, plain, "selection ({s}, {e}) changed the Lao glyph layout");
        }
    }
}

/// Renders the Lao string with Pi's `SGR 7` selection highlight.
#[test]
fn lao_reverse_video_selection_keeps_the_layout() {
    let _g = atlas_guard();
    if !register_lao_sangam_mn() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut plain = {
        let mut st = CellScreen::new(Grid::new(80, 0));
        st.set_rows(1);
        st.set_cell_size(cw as usize, cell_h as usize);
        let mut p = vtty::Parser::new();
        p.advance(&mut st, format!("❯ \x1b[38;2;104;130;16m{LAO}\x1b[0m").as_bytes());
        st.flush();
        let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
        layout_glyphs(&mut ct, 80.0 * cw)
            .iter()
            .filter_map(|p| p.glyph())
            .filter(|g| g.is_outline())
            .map(|g| (g.cell_col, g.pos.x.to_bits(), g.size.x.to_bits()))
            .collect::<Vec<_>>()
    };
    plain.sort();
    let bytes: Vec<usize> = LAO.char_indices().map(|(i, _)| i).collect();
    for &s in &bytes {
        for &e in &bytes {
            if e <= s {
                continue;
            }
            // Pi's selection: `SGR 7` re-applied after each inner code.
            let sel = format!("\x1b[7m\x1b[38;2;104;130;16m\x1b[7m{}\x1b[27m", &LAO[s..e]);
            let line = format!("❯ \x1b[38;2;104;130;16m{}{}\x1b[0m{}", &LAO[..s], sel, &LAO[e..]);
            let mut st = CellScreen::new(Grid::new(80, 0));
            st.set_rows(1);
            st.set_cell_size(cw as usize, cell_h as usize);
            let mut p = vtty::Parser::new();
            p.advance(&mut st, line.as_bytes());
            st.flush();
            let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
            let mut g = layout_glyphs(&mut ct, 80.0 * cw)
                .iter()
                .filter_map(|p| p.glyph())
                .filter(|g| g.is_outline())
                .map(|g| (g.cell_col, g.pos.x.to_bits(), g.size.x.to_bits()))
                .collect::<Vec<_>>();
            g.sort();
            if g != plain {
                panic!("selection ({s}, {e}) changed the layout");
            }
        }
    }
}

/// A selection edge before Lao text keeps each glyph on its own cell.
#[test]
fn lao_after_ascii_border_and_selection_keeps_positions() {
    let _g = atlas_guard();
    if !register_lao_sangam_mn() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let line = " │ The Lao tex\x1b[7mt \x1b[27m\x1b[38;2;184;70;132;49mຂອ້ຍກິນ\x1b[0m...:";
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, line.as_bytes());
    st.flush();
    let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();

    // The five Lao bases must all be present, each mapping to its own cell.
    let lao: Vec<_> = outline
        .iter()
        .filter(|g| g.cell_col >= 4 && g.cell_col <= 8)
        .map(|g| (g.cell_col, g.pos.x))
        .collect();
    assert_eq!(lao.len(), 5, "all five Lao bases must emit, got {lao:?}");
    for w in lao.windows(2) {
        assert!(w[0].1 < w[1].1, "Lao glyphs must advance monotonically, got {lao:?}");
    }
}

#[test]
fn lao_sara_aa_then_ascii_keeps_the_following_glyphs() {
    let _g = atlas_guard();
    if !register_lao_sangam_mn() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // `ກາ` joins `ກ` + the postposed `າ`; the ASCII after still emits.
    parser.advance(&mut state, "❯ ກາ abc".as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> =
        glyphs.iter().filter_map(|p| p.glyph()).filter(|g| g.is_outline()).collect();
    assert!(
        outline.len() >= 7,
        "the Lao base, vowel, and the three ASCII chars must emit, got {} glyphs",
        outline.len(),
    );
}

#[test]
fn lao_preposed_base_marks_and_postposed_keep_glyphs() {
    let _g = atlas_guard();
    if !register_lao_sangam_mn() {
        return;
    }
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // The `ເຂົ້າ` syllable must not be ZWSP-split; the next ASCII stays on-grid.
    parser.advance(&mut state, "❯ ເຂົ້າ abc".as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    let outline: Vec<_> = glyphs.iter().filter(|p| is_outline(p)).collect();
    // `ເຂົ້າ` shapes to four glyphs for its five chars (10 outlines total).
    assert_eq!(
        outline.len(),
        10,
        "the full syllable and the trailing abc must emit, got {:?}",
        outline
            .iter()
            .map(|g| (glyph(g).cell_col, glyph(g).cells, glyph(g).pos.x))
            .collect::<Vec<_>>(),
    );
}

/// Renders `text`, returning sorted outline glyphs.
#[allow(clippy::type_complexity, reason = "test helper returns glyph triples plus the text length")]
fn lao_outline(
    text: &str,
    cursor_col: Option<usize>,
    active_col: Option<usize>,
) -> Option<(usize, Vec<(u32, f32, f32)>)> {
    let (cw, cell_h) = test_font()?;
    let mut st = CellScreen::new(Grid::new(80, 0));
    st.set_rows(1);
    st.set_cell_size(cw as usize, cell_h as usize);
    let mut p = vtty::Parser::new();
    p.advance(&mut st, text.as_bytes());
    let ncols = st.cursor_col();
    if let Some(c) = cursor_col {
        // Move the cursor to `c` on the same row, `CUP` 1-based.
        p.advance(&mut st, format!("\x1b[1;{}H", c + 1).as_bytes());
    }
    st.flush();
    let mut ct =
        test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), cursor_col.is_some());
    while !jetfish_globals::Phase::cursor_blink_on() {
        jetfish_globals::Phase::toggle_cursor_blink();
    }
    if let Some(active) = active_col {
        ct.set_selection(SelectionState::Linear {
            anchor: CellPoint { col: 2, line: 0 },
            active: CellPoint { col: active as u16, line: 0 },
        });
    }
    let mut glyphs: Vec<(u32, f32, f32)> = layout_glyphs(&mut ct, 80.0 * cw)
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.is_outline())
        .map(|g| (g.cell_col, g.pos.x, g.size.x))
        .collect();
    // Sort by cell then x; atlas page order isn't the layout order.
    glyphs.sort_by_key(|a| (a.0, a.1.to_bits()));
    Some((ncols, glyphs))
}

/// The cursor through a below+tone cluster keeps glyph positions stable.
#[test]
fn lao_cursor_move_keeps_the_below_tone_cluster_layout() {
    let _g = atlas_guard();
    if !register_lao_sangam_mn() {
        return;
    }
    for text in ["❯ ເຂົ້າ abc", "❯ ຂົ້ອຍ abc", "❯ ຂົ້ abc"] {
        let Some((ncols, baseline)) = lao_outline(text, None, None) else {
            return;
        };
        for cursor_col in 0..=ncols {
            let Some((_, glyphs)) = lao_outline(text, Some(cursor_col), None) else {
                return;
            };
            assert_glyphs_match(&baseline, &glyphs, &format!("{text:?} cursor {cursor_col}"));
        }
    }
}

/// A selection over a below+tone cluster only recolors, never re-shapes.
#[test]
fn lao_selection_keeps_the_below_tone_cluster_layout() {
    let _g = atlas_guard();
    if !register_lao_sangam_mn() {
        return;
    }
    for text in ["❯ ເຂົ້າ abc", "❯ ຂົ້ອຍ abc", "❯ ຂົ້ abc"] {
        let Some((ncols, baseline)) = lao_outline(text, None, None) else {
            return;
        };
        for active in 2..=ncols {
            let Some((_, glyphs)) = lao_outline(text, None, Some(active)) else {
                return;
            };
            assert_glyphs_match(&baseline, &glyphs, &format!("{text:?} selection [2,{active}]"));
        }
    }
}
