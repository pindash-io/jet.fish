// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Span assembly: cursor byte ranges, `SGR` runs, and the shape hash.

use jetfish_text::{FontManager, Raster};

use super::*;

/// `cell_spans` returns the cursor cell's byte range to split the run there.
#[test]
fn cell_spans_returns_cursor_byte_range() {
    let screen = type_test_screen("λ ...".as_bytes());
    let cells = screen.visible_cells_at(0);

    // No cursor: no isolated range.
    let (text, _, cursor) = cell_spans(&cells, &screen.styles, None, None);
    assert_eq!(cursor, None);
    assert!(text.contains("..."), "text must keep the three dots: {text:?}");

    // Cursor on the middle dot, `cell index 3 in λ ...`.
    let (text, _, cursor) = cell_spans(&cells, &screen.styles, Some(3), None);
    let range = cursor.expect("cursor cell must produce a byte range");
    assert_eq!(&text[range], ".", "the cursor range must isolate exactly the middle dot");
}

/// A cursor on a wide glyph's second cell still isolates the whole glyph.
#[test]
fn cell_spans_cursor_on_wide_glyph_second_cell() {
    let screen = type_test_screen("\u{2705}\u{1F600}S".as_bytes());
    let cells = screen.visible_cells_at(0);

    // Columns: `✅`=0..1, `😀`=2..3, S=4. Both cells of `😀` isolate the emoji.
    for col in [2, 3] {
        let (text, _, cursor) = cell_spans(&cells, &screen.styles, Some(col), None);
        let range = cursor.unwrap_or_else(|| panic!("col {col} must hit a cell"));
        assert_eq!(&text[range], "\u{1F600}", "col {col} must isolate 😀");
    }
    // The S at column 4 still isolates S.
    let (text, _, cursor) = cell_spans(&cells, &screen.styles, Some(4), None);
    assert_eq!(&text[cursor.unwrap()], "S");
}

/// The shaping hash changes when the cursor moves onto or off a line.
#[test]
fn shape_hash_varies_with_cursor_col() {
    let screen = type_test_screen("λ ...".as_bytes());
    let cells = screen.visible_cells_at(0);

    let no_cursor = shape_hash(&cells, &screen.styles, None, None);
    let on_first = shape_hash(&cells, &screen.styles, Some(2), None);
    let on_middle = shape_hash(&cells, &screen.styles, Some(3), None);
    let on_third = shape_hash(&cells, &screen.styles, Some(4), None);
    assert_ne!(no_cursor, on_first);
    assert_ne!(on_first, on_middle);
    assert_ne!(on_middle, on_third);
}

/// The cursor must not split a ZWJ family into uneven members.
#[test]
fn zwj_family_cursor_does_not_overscale_first_member() {
    let _g = atlas_guard();
    let screen = type_test_screen("👨\u{200d}👩".as_bytes());
    let cells = screen.visible_cells_at(0);

    let bytes = TEST_FONT;
    let cell_w = FontManager::monospace_advance(bytes, 14.0 * 2.0).ceil();

    let font_manager = FontManager::shared();

    for cursor_col in [None, Some(0), Some(1)] {
        let mut font_context = font_manager.context();
        let (text, spans, cursor) = cell_spans(&cells, &screen.styles, cursor_col, None);
        register_test_font();
        let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
            parley::LayoutContext::new();
        let mut layout = parley::Layout::default();
        let cell_h = FontManager::measure_natural_line_height(Some(TEST_FAMILY), 14.0 * 2.0);
        jetfish_layout::build_line_layout(
            &mut layout,
            &mut font_context,
            &mut layout_cx,
            &text,
            (0, text.len()),
            &spans,
            jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            cell_h,
            [1.0; 4],
            [0.0; 4],
            &Palette::default(),
            cursor,
            &[],
            true,
        );
        layout.break_all_lines(Some(400.0));
        layout.set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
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
        .unwrap();
        let mut members: Vec<_> = glyphs
            .iter()
            .filter(|g| g.size().x > 0.0 && g.size().y > 0.0)
            .map(|g| (g.pos().x, g.size().x, g.size().y))
            .collect();
        members.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            members.len(),
            2,
            "cursor={cursor_col:?}: both members must render: {members:?}"
        );
        let w0 = members[0].1;
        let w1 = members[1].1;
        assert!(
            (w0 - w1).abs() <= 0.5,
            "cursor={cursor_col:?}: members must be equal size: {members:?}"
        );
        assert!(
            w0 <= cell_w + 1.0,
            "cursor={cursor_col:?}: first member must fit one cell: {members:?}"
        );
    }
}

/// `...` with the cursor on the middle dot rasterizes as three periods.
#[test]
fn dots_with_cursor_shape_into_separate_glyphs() {
    let _g = atlas_guard();
    let screen = type_test_screen("λ ...".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, cursor) = cell_spans(&cells, &screen.styles, Some(3), None);

    let bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    register_test_font();
    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h = FontManager::measure_natural_line_height(Some(TEST_FAMILY), 14.0 * 2.0);
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        &text,
        (0, text.len()),
        &spans,
        jetfish_geometry::Font {
            size: 14.0,
            scale_factor: 2.0,
            family: Some(TEST_FAMILY.into()),
            ..Default::default()
        },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &Palette::default(),
        cursor,
        &[],
        true,
    );
    layout.break_all_lines(Some(400.0));
    layout.set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
    let cell_w = FontManager::monospace_advance(bytes, 14.0 * 2.0).ceil();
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
    .unwrap();

    // Filter the small dots by ink height; exclude the full-height λ.
    let dots: Vec<_> =
        glyphs.iter().filter(|g| is_outline(g) && g.size().y > 0.0 && g.size().y < 10.0).collect();
    assert_eq!(
        dots.len(),
        3,
        "cursor-isolated `...` must be three separate glyphs (got {})",
        dots.len()
    );
    for g in &dots {
        assert!(
            g.size().x <= cell_w + 1.0,
            "each dot must fit one cell (size.x={}, cell_w={cell_w})",
            g.size().x
        );
    }
}

/// Backspace erases the accent's space cell, leaving the `❤` intact.
#[test]
fn cell_spans_delete_accent_mark() {
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "❤ \u{301}".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);
    assert_eq!(cells.combining(1), Some("\u{301}"));
    // del, `0x7f` moves left one cell and erases it, which is the accent's base.
    parser.advance(&mut screen, "\x7f".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);
    assert_eq!(cells.combining(1), None, "DEL must remove the accent");
    assert_eq!(cells.cells[1].ch(), ' ');
    assert_eq!(cells.cells[0].ch(), '❤', "the heart must survive");
}

/// A combining minus on a space renders on the space's cell, not under `ｶ`.
#[test]
fn cell_spans_wide_base_space_mark_stays_on_space() {
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "佞\u{1FE0F}  \u{0320}\u{FF76}".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    // The mark combines with the space, not a following glyph.
    assert_eq!(cells.combining(3), Some("\u{0320}"));
    let (glyphs, cell_w) = rasterize_test_line(&text, &spans);
    // The combining minus is a thin mark on the second space, before `ｶ`.
    let mark = glyphs.iter().find(|g| is_outline(g) && g.size().y > 0.0 && g.size().y < 10.0);
    let mark = mark.expect("the combining minus must render as a thin mark");
    assert!(
        mark.pos().x < 5.0 * cell_w,
        "the mark must sit before ｶ (x={} < {})",
        mark.pos().x,
        5.0 * cell_w
    );
}

/// The alt screen resolves the combining minus the same as the main screen.
#[test]
fn cell_spans_alt_screen_combining_minus() {
    let mut screen = CellScreen::new(Grid::new(20, 1));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "\x1b[?1049h".as_bytes());
    parser.advance(&mut screen, "佞\u{1FE0F}  \u{0320}\u{FF76}".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    assert_eq!(cells.combining(3), Some("\u{0320}"), "mark on the 2nd space");
    let (glyphs, cell_w) = rasterize_test_line(&text, &spans);
    let mark = glyphs.iter().find(|g| is_outline(g) && g.size().y > 0.0 && g.size().y < 10.0);
    let mark = mark.expect("alt screen: the combining minus must render as a thin mark");
    assert!(mark.pos().x < 5.0 * cell_w, "alt screen: mark before ｶ");
}

/// The tmux echo still lands the accent on the space, not an offset cell.
#[test]
fn cell_spans_tmux_alt_screen() {
    let mut screen = CellScreen::new(Grid::new(20, 1));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "\x1b[?1049h\x1b[2;3H".as_bytes());
    parser.advance(&mut screen, "❤ \x08 \u{301}".as_bytes());
    parser.advance(&mut screen, "\x08\x08\x1b[91m❤\x1b[39m \x08 \u{301}".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    assert!(text.contains('\u{301}'), "text={text:?}");
    // The accent must attach to the space, cell 3, not the `❤`, cell 2.
    assert_eq!(cells.combining(3), Some("\u{301}"));
    assert_eq!(cells.combining(2), None);
    // The accent's quad sits on the space's cell, not the `❤`'s.
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // The accent is 0 cells right of the `❤` at cell 3, not on top of it.
    let heart = glyphs.iter().find(|g| is_color_glyph(g));
    let accent = glyphs.iter().find(|g| is_outline(g) && g.size().y > 4.0);
    if let (Some(h), Some(a)) = (heart, accent) {
        assert!(a.pos().x > h.pos().x, "accent.x={} must be > heart.x={}", a.pos().x, h.pos().x);
    }
}

/// `# ❤ ́` prompt: the accent lands on the space.
#[test]
fn cell_spans_hash_prompt_accent() {
    let mut screen = CellScreen::new(Grid::new(20, 1));
    screen.set_rows(4);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "\x1b[?1049h\x1b[4;3H".as_bytes());
    parser.advance(&mut screen, "#\x1b[91m❤\x1b[39m \x08 \u{301}\x08\x08".as_bytes());
    parser.advance(&mut screen, "\x08\x1b[31m#❤ \x08 \u{301}\x08\x08\x1b(B\x1b[m".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(3);
    // The accent attaches to the space, not a fresh cell.
    assert_eq!(cells.combining(4), Some("\u{301}"), "accent must be on the space after ❤");
    assert_eq!(cells.combining(3), None);
}

/// Each accent renders on the space right after its heart, no gap.
#[test]
fn cell_spans_tmux_prompt_accent_pos() {
    let mut screen = CellScreen::new(Grid::new(20, 1));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, "λ \x1b[91m❤\x1b[39m \u{301}\x1b[36m❤\x1b[39m \u{301}".as_bytes());
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    assert_eq!(cells.combining(3), Some("\u{301}"));
    assert_eq!(cells.combining(5), Some("\u{301}"));
    let (glyphs, cell_w) = rasterize_test_line(&text, &spans);
    // Both accents are masks; the acute anchors at/left of the space's cell.
    let accents: Vec<_> =
        glyphs.iter().filter(|g| is_outline(g) && g.size().y > 4.0 && g.size().y < 10.0).collect();
    assert_eq!(accents.len(), 2, "expected two accent glyphs");
    let heart = glyphs.iter().find(|g| is_color_glyph(g)).unwrap();
    let accent = accents[0];
    // The accent anchors one cell past the heart's advance, ~2 cells out.
    assert!(
        accent.pos().x >= heart.pos().x + cell_w && accent.pos().x < heart.pos().x + 2.0 * cell_w,
        "accent.x={} must be at the base's advance (heart.x={})",
        accent.pos().x,
        heart.pos().x
    );
}

/// An `SGR` between a space and its mark does not break the grapheme.
#[test]
fn cell_spans_sgr_split_accents_attach_to_spaces() {
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    // Three hearts, each accent colored cyan by a separate `SGR`.
    parser.advance(&mut screen, "❤ \u{301}❤ \u{301}❤ \u{301}".as_bytes());
    parser.advance(
            &mut screen,
            "\x1b[91m❤\x1b[39m \x1b[36m\u{301}❤\x1b[39m \x1b[36m\u{301}❤\x1b[39m \x1b[36m\u{301}\x1b[39m".as_bytes(),
        );
    screen.flush();
    let cells = screen.visible_cells_at(0);
    // Accents on the spaces, cols 1, 3, 5, not the hearts (0, 2, 4).
    assert_eq!(cells.combining(1), Some("\u{301}"));
    assert_eq!(cells.combining(3), Some("\u{301}"));
    assert_eq!(cells.combining(5), Some("\u{301}"));
    assert_eq!(cells.combining(0), None);
    assert_eq!(cells.combining(2), None);
    assert_eq!(cells.combining(4), None);
}

/// A ZWSP splits a composing base's mark, but not a non-composing base's.
#[test]
fn cell_spans_ascii_mark_is_split() {
    let screen = type_test_screen("e\u{301} ESC S".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, _spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    assert_eq!(
        text, "e\u{200B}\u{301} ESC S",
        "composing base must gain a ZWSP split (to stop é composition)"
    );
}

/// `!=` stays two cells; the `calt` ligature is disabled.
#[test]
fn neq_ligature_stays_two_cells() {
    let (_, glyphs) = collect_mark_glyphs(b"!=");
    let cells: Vec<u8> = glyphs.iter().map(|g| g.2).collect();
    assert_eq!(cells, vec![1, 1], "`!=` must shape as two 1-cell glyphs (`!` `=`), not a ligature");
}

/// A same-char fg boundary keeps `..` + `.`, not three bare dots.
#[test]
fn fg_boundary_keeps_two_dots_ligated() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[31m..\x1b[32m.\x1b[39m");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(12, 1), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 12.0 * cw);
    let masks: Vec<_> = glyphs.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(
        masks.len(),
        2,
        "`..` + `.` across a fg boundary must shape as a 2-dot ligature + a lone dot"
    );
    assert!(
        masks[0].size().x > cw,
        "first glyph must be the 2-dot ligature (size.x={}, cell_w={cw})",
        masks[0].size().x
    );
    assert!(
        masks[1].size().x <= cw,
        "second glyph must be the lone dot (size.x={}, cell_w={cw})",
        masks[1].size().x
    );
}

#[test]
fn cell_spans_paste_echo() {
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    // The paste: raw "`❤` `́`" + the shell's `SGR`-colored echo.
    parser.advance(&mut screen, "❤ \u{301}".as_bytes());
    parser.advance(
        &mut screen,
        "\x1b[2D\x1b[91m❤\x1b[39m \x1b[36m\u{301}\x1b[39m\r\x1b[4C".as_bytes(),
    );
    screen.flush();
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    // The accent survives both writes, attached to the space's cell.
    assert!(text.contains('\u{301}'), "text={text:?}");
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // The accent must rasterize as a visible, non-1×0 Mask glyph.
    let accent = glyphs.iter().find(|g| is_outline(g) && g.size().y > 4.0);
    assert!(accent.is_some(), "no visible accent in {} glyphs", glyphs.len());
}

/// `❤ VS16 REP` renders two glyphs; the `REP`'d one is not dropped.
#[test]
fn cell_spans_rep_emoji_renders() {
    let screen = type_test_screen("❤\u{fe0f}\x1b[b".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    // Full cell-term path: shape the cell text, rasterize, drain.
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    assert_eq!(glyphs.len(), 2, "expected 2 glyphs (❤VS16 + REP'd ❤)");
    // The `REP`'d `❤` is the second glyph: 1 cell wide, at col 2, x is 34.
    let second = &glyphs[1];
    assert!(
        (second.pos().x - 34.0).abs() <= 1.0,
        "REP'd ❤ must sit at col 2 (x={})",
        second.pos().x
    );
    assert!(second.size().x <= 17.0 + 1.0, "REP'd ❤ must be 1 cell (size={})", second.size().x);
}

#[test]
fn cell_spans_rep_emoji_text() {
    let screen = type_test_screen("❤\u{fe0f}\x1b[b".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, _spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    assert_eq!(text, "❤\u{fe0f}❤", "REP'd ❤ must be in the cell text");
}

/// The block cursor must not tint the next emoji ("jitter").
#[test]
fn selection_redraw_does_not_tint_the_next_emoji() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(3);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, "👨👩😀".as_bytes());
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(20, 3), glam::Vec2::new(cw, cell_h), true);
    let width = 20.0 * cw;
    let _ = layout_glyphs(&mut ct, width);

    // Redraw the first emoji with a fg/bg swap, cursor on the next.
    parser.advance(
        &mut ct.0.state,
        b"\x1b[1;1H\x1b[0;38;2;255;252;240;48;2;16;15;15m\xf0\x9f\x91\xa8\x1b[0m",
    );
    ct.0.state.flush();
    let glyphs = layout_glyphs(&mut ct, width);

    let mut emoji: Vec<_> =
        glyphs.iter().filter(|g| is_color_glyph(g)).map(|g| (g.pos().x, glyph(g).color)).collect();
    emoji.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(emoji.len(), 3, "three emoji glyphs");
    let man = emoji[0].1;
    let woman = emoji[1].1;
    let grin = emoji[2].1;
    assert_ne!(man, woman, "the selected man is inverse, the woman is not");
    assert_eq!(
        woman, grin,
        "the block cursor on 👩 must not tint it, it keeps the unselected color"
    );
}

#[test]
fn cell_spans_resolve_colors_and_text() {
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    // "red" in ANSI red, then default " plain".
    parser.advance(&mut screen, b"\x1b[31mred\x1b[0m plain");
    let cells = screen.visible_cells_at(0);
    let (text, spans, _cursor) = cell_spans(&cells, &screen.styles, None, None);
    assert_eq!(text, "red plain");
    // The red span covers bytes 0..3 with the raw ANSI-red palette id.
    let red = spans.iter().find(|s| s.range.start == 0 && s.range.end == 3).expect("red span");
    assert_eq!(red.style.fg, ColorId(1));
    assert_eq!(red.style.bg, vtty::DEFAULT_BG_ID);
}

/// A red `>` next to a black `/` breaks the `slash_greater` ligature.
#[test]
fn slash_keeps_its_own_color_between_red_punctuation() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(20, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[31m-\x1b[39m/\x1b[31m>");
    state.flush();

    // Three spans: red `-`, default `/`, red `>`.
    let cells = state.visible_cells_at(0);
    let (text, spans, _) = cell_spans(&cells, &state.styles, None, None);
    assert_eq!(text, "-/>");
    assert_eq!(spans.len(), 3, "spans: {spans:?}");
    assert_eq!(spans[0].style.fg, ColorId(1), "`-` red");
    assert_eq!(spans[1].style.fg, vtty::DEFAULT_FG_ID, "`/` default");
    assert_eq!(spans[2].style.fg, ColorId(1), "`>` red");

    // The middle slash is full-height, not a collapsed spacer.
    let mut ct = test_term(state, U16Vec2::new(20, 1), glam::Vec2::new(cw, cell_h), true);
    let glyphs = layout_glyphs(&mut ct, 20.0 * cw);
    let mut masks: Vec<_> = glyphs.iter().filter(|g| is_outline(g)).collect();
    masks.sort_by(|a, b| a.pos().x.total_cmp(&b.pos().x));
    assert_eq!(masks.len(), 3, "three glyphs: {masks:?}");
    assert_eq!(glyph(masks[0]).color, glyph(masks[2]).color, "`-` and `>` share the red color");
    assert_ne!(glyph(masks[1]).color, glyph(masks[0]).color, "`/` must keep its own default color");
    assert!(masks[1].size().y > 0.0, "`/` must be a full-height glyph, not a zero-size spacer");
    assert!(
        masks[2].size().x <= cw,
        "`>` must be a lone 1-cell glyph, not the fused slash_greater arrow"
    );
}

/// A ZWSP only goes between two non-ASCII cells, not after an ASCII cell.
#[test]
fn zwsp_only_separates_two_non_ascii_cells() {
    let (text, _) = type_cell_spans("a ຂ".as_bytes());
    assert_eq!(text, "a ຂ", "ASCII before the base must not insert a ZWSP");

    let (text, _) = type_cell_spans("ຂອ".as_bytes());
    assert_eq!(text, "ຂອ", "a base and its postposed vowel stay joined");

    let (text, _) = type_cell_spans("ກຂ".as_bytes());
    assert_eq!(text, "ກ\u{200B}ຂ", "two non-ASCII bases must stay separated");

    let (text, _) = type_cell_spans(" │".as_bytes());
    assert_eq!(text, " │", "box-drawing after ASCII must not insert a ZWSP");
}

/// A Thai preposed vowel stays with its base, no ZWSP.
#[test]
fn thai_preposed_vowel_keeps_its_base() {
    let (text, _) = type_cell_spans("เก".as_bytes());
    assert_eq!(text, "เก", "preposed เ must not be ZWSP-split from its base");
}
