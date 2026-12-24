// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-line shape cache: reuse, invalidation, and hover underlines.

use super::*;

/// Re-laying out unchanged content must not re-shape.
///
/// Per-line shape cache, `line_layouts` is content-addressed, so the
/// second pass hits and `build_into`, parley itemize + shape is skipped for
/// every line.
#[test]
fn unchanged_content_reuses_the_shape_cache() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(4);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"alpha\nbeta\ngamma\ndelta");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 4), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;

    let _ = layout_glyphs(&mut ct, width);
    let shapes = ct.0.ext.shaping.line_layouts.len();
    assert!(shapes >= 4, "four distinct lines must each shape once (got {shapes})");

    // No content change: the next layout must add no shape.
    let _ = layout_glyphs(&mut ct, width);
    assert_eq!(
        ct.0.ext.shaping.line_layouts.len(),
        shapes,
        "unchanged content must hit the shape cache, not re-shape"
    );
}

/// Overwriting one line must shape only that line, plus its cursor-isolation
/// variant: the other lines are content-addressed and reused. If the whole
/// window re-shaped on every change, this would add 5 shapes, not <= 2.
#[test]
fn overwriting_one_line_shapes_only_that_line() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"aaaaa\nbbbbb\nccccc\nddddd\neeeee");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let _ = layout_glyphs(&mut ct, width);
    let _ = jetfish_term::take_shape_misses();

    // Overwrite row 3, index 2 with new text; the cursor lands there, so
    // the old cursor line also re-shapes once, cursor isolation removed.
    parser.advance(&mut ct.0.state, b"\x1b[3;1Hxxxxx");
    ct.0.state.flush();
    let _ = layout_glyphs(&mut ct, width);
    let misses = jetfish_term::take_shape_misses();

    assert!(
        (1..=2).contains(&misses),
        "overwriting one line must shape it (and at most its cursor-isolation variant), got {misses} new shapes"
    );
}

#[test]
fn hover_hyperlink_underlines_the_link() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    // One `OSC 8` link around five cells of text.
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b]8;;https://example.com\x1b\\hello\x1b]8;;\x1b\\");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    // A thin solid quad near the bottom is the underline decoration, the text
    // glyph and any cursor fill are cell-height.
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    // No hover: no underline.
    let before = layout_glyphs(&mut ct, width);
    assert_eq!(before.iter().filter(thin).count(), 0);

    // Hover the link: the underline appears.
    ct.set_hover_link(Some("https://example.com"), 0, 0);
    let after = layout_glyphs(&mut ct, width);
    assert!(
        after.iter().filter(thin).count() >= 1,
        "hovered hyperlink must draw a thin underline quad"
    );

    // Clear the hover: the underline disappears again.
    ct.set_hover_link(None, 0, 0);
    let cleared = layout_glyphs(&mut ct, width);
    assert_eq!(cleared.iter().filter(thin).count(), 0);
}

#[test]
fn hover_hyperlink_underlines_plain_url() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // No `OSC 8:` a bare URL must still hover/click.
    parser.advance(&mut state, b"https://x.com/home");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    let before = layout_glyphs(&mut ct, width);
    assert_eq!(before.iter().filter(thin).count(), 0);

    ct.set_hover_link(Some("https://x.com/home"), 0, 0);
    let after = layout_glyphs(&mut ct, width);
    assert!(after.iter().filter(thin).count() >= 1, "hovered plain URL must draw an underline");
}

#[test]
fn wrapped_plain_url_underlines_both_pieces() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"https://x.com/home");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(10, 2), glam::Vec2::new(cw, cell_h), true);
    let width = 10.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    // Hover the second wrapped piece; both physical lines must underline.
    ct.set_hover_link(Some("https://x.com/home"), 1, 0);
    let glyphs = layout_glyphs(&mut ct, width);
    assert_eq!(
        glyphs.iter().filter(thin).count(),
        "https://x.com/home".len(),
        "a wrapped URL must underline across every physical piece"
    );
}

#[test]
fn hover_re_layouts_every_wrapped_piece_after_a_cached_pass() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"https://x.com/home");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(10, 2), glam::Vec2::new(cw, cell_h), true);
    let width = 10.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    // First pass with no hover caches both physical lines.
    let _ = layout_glyphs(&mut ct, width);
    // Hover the second wrapped piece; the cached first piece must re-layout
    // too, or only the hovered line underlines.
    ct.set_hover_link(Some("https://x.com/home"), 1, 0);
    let glyphs = layout_glyphs(&mut ct, width);
    assert_eq!(
        glyphs.iter().filter(thin).count(),
        "https://x.com/home".len(),
        "a wrapped URL must underline across every physical piece after a cached pass"
    );
}

#[test]
fn hover_underlines_the_hovered_row_of_identical_rows() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    // Four rows with the *same* content and no cursor among them, like a
    // screen printing one link four times: content alone cannot tell them
    // apart, so the cache key must carry which row is hovered.
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(6);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(
        &mut state,
        b"https://dev.local\r\nhttps://dev.local\r\nhttps://dev.local\r\nhttps://dev.local",
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 6), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;
    let underline_row = |ct: &mut CellTerm| -> f32 {
        let ys: Vec<f32> = layout_glyphs(ct, width)
            .iter()
            .filter(thin)
            .map(|g| (g.pos().y / cell_h).round())
            .collect();
        assert_eq!(ys.len(), "https://dev.local".len(), "one row of underlines, got {ys:?}");
        assert!(ys.windows(2).all(|w| w[0] == w[1]), "every underline on one row, got {ys:?}");
        ys[0]
    };

    ct.set_hover_link(Some("https://dev.local"), 0, 0);
    let first = underline_row(&mut ct);
    ct.set_hover_link(Some("https://dev.local"), 3, 0);
    let last = underline_row(&mut ct);
    assert!(last > first, "the underline follows the hovered row: first={first} last={last}");
}

#[test]
fn hover_underlines_only_the_occurrence_under_the_pointer() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    // Two occurrences of one `OSC 8` URI on one logical line.
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(3);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(
        &mut state,
        b"\x1b]8;;https://dev.local\x1b\\https://dev.local\x1b]8;;\x1b\\ \x1b]8;;https://dev.local\x1b\\https://dev.local\x1b]8;;\x1b\\",
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 3), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    // Hover the first occurrence: 18 cells, not the whole run.
    ct.set_hover_link(Some("https://dev.local"), 0, 0);
    let glyphs = layout_glyphs(&mut ct, width);
    assert_eq!(
        glyphs.iter().filter(thin).count(),
        "https://dev.local".len(),
        "only the hovered occurrence underlines"
    );
}

#[test]
fn hover_underlines_a_link_on_a_wrapped_line_after_wide_glyphs() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    // Ten columns of wide glyphs wrap the line, so the second physical line's
    // cell offset, 10 and char offset, 5 disagree; the underline test
    // compares cells.
    let mut state = CellScreen::new(Grid::new(10, 0));
    state.set_rows(4);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(
        &mut state,
        b"\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad \
          \x1b]8;;https://dev.local\x1b\\https://dev.local\x1b]8;;\x1b\\",
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(10, 4), glam::Vec2::new(cw, cell_h), true);
    let width = 10.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    // The space starts line 1; the URL follows it at column 1.
    ct.set_hover_link(Some("https://dev.local"), 1, 1);
    let glyphs = layout_glyphs(&mut ct, width);
    assert_eq!(
        glyphs.iter().filter(thin).count(),
        "https://dev.local".len(),
        "a link wrapped past wide glyphs must underline whole"
    );
}

#[test]
fn hover_underlines_a_link_whose_grid_column_past_wide_glyphs_exceeds_cells() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    // Ten wide glyphs fill 20 columns; the two-cell link starts at grid
    // column 20, but its visible-cell index is 10. The hover column is a
    // grid column, so the range lookup must map it to a visible cell first.
    let mut state = CellScreen::new(Grid::new(22, 0));
    let mut parser = vtty::Parser::new();
    parser.advance(
        &mut state,
        b"\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\
          \xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\xe4\xb8\xad\
          \x1b]8;;https://ab\x1b\\ab\x1b]8;;\x1b\\",
    );
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(22, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 22.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    ct.set_hover_link(Some("https://ab"), 0, 20);
    let glyphs = layout_glyphs(&mut ct, width);
    assert_eq!(glyphs.iter().filter(thin).count(), 2, "both link cells must underline");
}

#[test]
fn hover_underlines_only_the_target_plain_url() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(3);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"https://dev.local https://space.local");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 3), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let thin = |g: &&Primitive| is_solid(g) && g.size().y < cell_h * 0.5;

    ct.set_hover_link(Some("https://dev.local"), 0, 0);
    let glyphs = layout_glyphs(&mut ct, width);
    let underlines = glyphs.iter().filter(thin).count();
    assert_eq!(
        underlines,
        "https://dev.local".len(),
        "only the hovered URL's cells should underline"
    );
}

#[test]
fn logical_cells_text_joins_wrapped_plain_url() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(10, 0));
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"https://x.com/home");
    state.flush();

    let ct = test_term(state, U16Vec2::new(10, 2), glam::Vec2::new(cw, cell_h), true);
    assert!(ct.0.state.lines.len() >= 2, "URL must hard-wrap at 10 cols");
    let (_, text, offsets) = ct.logical_cells_text(0);
    assert_eq!(text, "https://x.com/home");
    assert_eq!(offsets.len(), 2, "both wrapped pieces belong to one token");
}

#[test]
fn hyperlink_at_maps_through_disk_archive_offset() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b]8;;https://example.com\x1b\\hello\x1b]8;;\x1b\\\n");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    // Simulate one archived scrollback line ahead of the in-memory ring.
    ct.0.ext.scrollback.archive.line_count = 1;
    let view_start = ct.viewport_start_line(0.0);
    let linked_abs: usize = 1; // the first in-memory line
    let row = linked_abs.saturating_sub(view_start);
    let local_y = row as f32 * cell_h + cell_h * 0.5;
    let local_x = cw * 2.0;

    assert_eq!(
        ct.hyperlink_at(local_x, local_y, 0.0),
        Some(("https://example.com".to_string(), None)),
        "the combined-space line index must map back into the in-memory ring"
    );
}

#[test]
fn clearing_hover_does_not_relayout_when_none_active() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);

    let gen_before = ct.layout_generation();
    assert!(!ct.set_hover_link(None, 0, 0));
    assert!(!ct.set_hover_link(None, 1, 0), "line change with no hover must not relayout");
    assert_eq!(ct.layout_generation(), gen_before);

    assert!(ct.set_hover_link(Some("https://x.com"), 1, 0));
    assert_ne!(ct.layout_generation(), gen_before, "hover activation must relayout");

    let gen_hover = ct.layout_generation();
    assert!(ct.set_hover_link(None, 2, 0));
    assert_ne!(ct.layout_generation(), gen_hover, "hover clear must relayout");
}

/// SCP-style streaming: `\r` rewrite the current line, then `\r\n` scroll.
/// Each scroll adds one new line. The old lines that scroll up must hit the
/// shape cache, their content is unchanged, so each scroll is exactly one
/// shape miss, never a re-shape of an old line.
#[test]
fn scp_scroll_only_shapes_new_lines() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), true);
    let width = 80.0 * cw;
    let mut parser = vtty::Parser::new();
    let mut feed = |ct: &mut CellTerm, i: usize| {
        parser.advance(
            &mut ct.0.state,
            format!("\rfile{i:03}.rs 0%\rfile{i:03}.rs 100%\r\n").as_bytes(),
        );
        ct.0.state.flush();
    };

    // Fill the 5-row viewport.
    for i in 0..5 {
        feed(&mut ct, i);
    }
    let _ = layout_glyphs(&mut ct, width);
    let _ = jetfish_term::take_shape_misses();

    // Scroll one file at a time: each is exactly one new shape.
    for i in 5..15 {
        feed(&mut ct, i);
        let _ = layout_glyphs(&mut ct, width);
        let misses = jetfish_term::take_shape_misses();
        assert_eq!(
            misses, 1,
            "scroll {i} must shape only its new line (no re-shape of old lines), got {misses}"
        );
    }
}

#[test]
fn reshape_shorter_line_does_not_leave_stale_glyphs() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    // A five-glyph border line: `┌───┐`
    parser.advance(&mut state, "\u{250c}\u{2500}\u{2500}\u{2500}\u{2510}".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(20, 1), glam::Vec2::new(cw, cell_h), true);
    let width = 20.0 * cw;
    let first = layout_glyphs(&mut ct, width);
    let first_outline = first.iter().filter(|g| is_outline(g)).count();
    assert_eq!(first_outline, 5, "the five border glyphs render first");

    // Overwrite with a single 'x': the cached layout must not keep the old
    // four border glyphs, a build_into reuse bug left them behind.
    parser.advance(&mut ct.0.state, b"\x1b[H\x1b[Kx");
    ct.0.state.flush();
    let second = layout_glyphs(&mut ct, width);
    let second_outline = second.iter().filter(|g| is_outline(g)).count();
    assert_eq!(second_outline, 1, "reshape must drop the four stale border glyphs");
}
