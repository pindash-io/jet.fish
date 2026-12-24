// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Devanagari, Devanagari Sangam MN layout: the `्क` virama cluster, which
//! the `Insc`-driven joins keep together.

use super::*;

/// Registers Devanagari Sangam MN if the system ships it. `false` means skip.
fn register_devanagari() -> bool {
    register_font("Devanagari Sangam MN")
}

/// Renders `text` with an optional cursor column (`CUP`) or cell selection and
/// returns the outline glyphs `, cell_col, pos.x, size.x`, sorted so two
/// layouts compare glyph-by-glyph.
#[allow(clippy::type_complexity, reason = "test helper returns glyph triples plus the text length")]
fn devanagari_outline(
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
    glyphs.sort_by_key(|a| (a.0, a.1.to_bits()));
    Some((ncols, glyphs))
}

/// The cursor and a cell selection moving through the `्क` virama cluster must
/// keep the glyphs byte-stable: the virama joins the following consonant, so
/// the cluster never splits.
#[test]
fn devanagari_virama_cluster_keeps_its_layout() {
    let _g = atlas_guard();
    if !register_devanagari() {
        return;
    }
    let text = "❯ क्क abc";
    let Some((ncols, baseline)) = devanagari_outline(text, None, None) else {
        return;
    };
    for cursor_col in 0..=ncols {
        let Some((_, glyphs)) = devanagari_outline(text, Some(cursor_col), None) else {
            return;
        };
        assert_glyphs_match(&baseline, &glyphs, &format!("{text:?} cursor {cursor_col}"));
    }
    for active in 2..=ncols {
        let Some((_, glyphs)) = devanagari_outline(text, None, Some(active)) else {
            return;
        };
        assert_glyphs_match(&baseline, &glyphs, &format!("{text:?} selection [2,{active}]"));
    }
}
