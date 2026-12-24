use super::*;

fn cjk_sizes(seq: &str) -> Vec<(usize, f32)> {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return vec![];
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(24);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, seq.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 24), glam::Vec2::new(cw, cell_h), false);
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.is_outline() && g.cells == 2)
        .map(|g| (g.cell_col as usize, g.size.x))
        .collect()
}

#[test]
fn pi_cursor_and_drag_cases() {
    let base = "詠泳咏→↔怺栐咏水";
    // Cursor moves across the chars, `SGR` 7 inverts one grapheme at a time.
    for i in 0..base.chars().count() {
        let sel: String = base.chars().skip(i).take(1).collect();
        let pre: String = base.chars().take(i).collect();
        let rest: String = base.chars().skip(i + 1).collect();
        let seq = format!("\x1b[22;1H\x1b[2K{pre}\x1b[7m{sel}\x1b[27m{rest}\x1b[7m \x1b[27m");
        let cjk = cjk_sizes(&seq);
        for &(_, s) in &cjk {
            assert!(s > 10.0, "cursor at {i} ({sel}) collapsed: {cjk:?}");
        }
        assert_eq!(cjk.len(), 7, "cursor at {i} ({sel}): {cjk:?}");
    }
    // Drag selection expanding, `SGR` 7 inverts a growing prefix.
    for n in 0..=base.chars().count() {
        let sel: String = base.chars().take(n).collect();
        let rest: String = base.chars().skip(n).collect();
        let seq = format!("\x1b[22;1H\x1b[2K\x1b[7m{sel}\x1b[27m{rest}\x1b[7m \x1b[27m");
        let cjk = cjk_sizes(&seq);
        for &(_, s) in &cjk {
            assert!(s > 10.0, "drag {n} collapsed: {cjk:?}");
        }
        assert_eq!(cjk.len(), 7, "drag {n}: {cjk:?}");
    }
}
