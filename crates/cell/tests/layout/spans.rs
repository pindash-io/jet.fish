// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Span assembly: cursor byte ranges, `SGR` runs, and the shape hash.

use jetfish_text::{FontManager, Raster};

use super::*;

/// `cell_spans` must return the byte range of the cursor cell in the shaped
/// text, so `build_line_layout` can break the shaping run there.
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

/// Wide glyph is one materialized cell spanning two columns.  Cursor on its
/// second cell must still isolate the whole glyph, the `✅😀S` alt-screen shift:
/// a cursor on `😀`'s second cell used to miss its byte range.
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

/// Shaping hash must change when the cursor moves onto/off a line,
/// otherwise the cached parley layout, with the old ligature is reused.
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

/// ZWJ family with the cursor on either member, or neither must keep both
/// members the same size: the cursor isolation, `FontFeatures` run break, must
/// not split the family into a 2-cell first member + 1-cell second member, the
/// `👨‍👩` first-bigger bug.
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
        font_context.collection.register_fonts(TEST_FONT.to_vec().into(), None);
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

/// Cell-screen repro.
///
/// `...` with the cursor on the middle dot must rasterize as three separate
/// period glyphs, not the 32px `period_period_period.liga` ligature.
#[test]
fn dots_with_cursor_shape_into_separate_glyphs() {
    let _g = atlas_guard();
    let screen = type_test_screen("λ ...".as_bytes());
    let cells = screen.visible_cells_at(0);
    let (text, spans, cursor) = cell_spans(&cells, &screen.styles, Some(3), None);

    let bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    font_context.collection.register_fonts(TEST_FONT.to_vec().into(), None);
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

    // The three dots are small mask glyphs, ≈6×4; the `λ` prompt char is a
    // full-height mask, ≈16×21 and must be excluded. Filter by ink height,
    // not y: the baseline moved when the line height changed.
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

/// `❤ <space> ́` + del: destructive backspace erases the space cell that
/// carries the combining accent, leaving the `❤` intact.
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

/// `佞🸏  ̠ｶ`: a combining minus on a space between a wide CJK and `ｶ`:
/// the mark must render on the space's cell, left of `ｶ`, not under `ｶ`.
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
    // The combining minus is a thin mark, size.y > 0, < 10 on the
    // second space, col 4, x≈73, before `ｶ`, col 5, `x=85`, not a full
    // cell and not under `ｶ`., `🸏` is 1 cell, so both spaces stay visible.
    let mark = glyphs.iter().find(|g| is_outline(g) && g.size().y > 0.0 && g.size().y < 10.0);
    let mark = mark.expect("the combining minus must render as a thin mark");
    assert!(
        mark.pos().x < 5.0 * cell_w,
        "the mark must sit before ｶ (x={} < {})",
        mark.pos().x,
        5.0 * cell_w
    );
}

/// `佞🸏  ̠ｶ` pasted in the ALT screen: the combining-minus must resolve
/// the same as the main screen, Menlo fallback, not Lilex's .notdef.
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

/// `❤ <space> ́` pasted inside tmux, alt screen: the shell sends a
/// backspace-based echo, `❤ \x08 \xcc\x81`, then `\x08\x08` + `SGR` `❤`,+
/// ` \x08 \xcc\x81`), not the main screen's `\r\x1b[4C`. The accent must
/// land on the space, not the `❤` or an offset cell.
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
    // Full rendering: the accent's quad must sit on the space's cell,
    // not the `❤`'s cell.
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // The `❤`, color glyph is at cell 2, x≈2·cell_w; the accent, Mask, 0-cell,
    // must be right of it, cell 3, not on top of the `❤`.
    let heart = glyphs.iter().find(|g| is_color_glyph(g));
    let accent = glyphs.iter().find(|g| is_outline(g) && g.size().y > 4.0);
    if let (Some(h), Some(a)) = (heart, accent) {
        assert!(a.pos().x > h.pos().x, "accent.x={} must be > heart.x={}", a.pos().x, h.pos().x);
    }
}

/// `# ❤ ́` prompt.
///
/// `#` + `SGR` `❤` + space + `BS` + space + `́` + `BS`.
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
    // `#`, col 2, `❤`, col 3, space+`́`, col 4: the accent attaches to the
    // space, not a fresh cell.
    assert_eq!(cells.combining(4), Some("\u{301}"), "accent must be on the space after ❤");
    assert_eq!(cells.combining(3), None);
}

/// tmux's fish prompt `λ ❤ ́❤ ́`, `SGR`-colored hearts + accents on the following
/// spaces: the accent must render on the space immediately after its heart, not
/// one cell right with a visible gap.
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
    // Both accents must be Mask glyphs; the first accent's ink must not be a full
    // cell to the right of its heart, the acute's bearing_x is negative, so it
    // anchors at/left of the space's cell.
    let accents: Vec<_> =
        glyphs.iter().filter(|g| is_outline(g) && g.size().y > 4.0 && g.size().y < 10.0).collect();
    assert_eq!(accents.len(), 2, "expected two accent glyphs");
    let heart = glyphs.iter().find(|g| is_color_glyph(g)).unwrap();
    let accent = accents[0];
    // The mark anchors at the pen after its base, the space's advance = one cell
    // past the heart, so the accent sits ~2 cells after the heart's start, not on
    // the heart, not 3 cells out.
    assert!(
        accent.pos().x >= heart.pos().x + cell_w && accent.pos().x < heart.pos().x + 2.0 * cell_w,
        "accent.x={} must be at the base's advance (heart.x={})",
        accent.pos().x,
        heart.pos().x
    );
}

/// Fish echo colors each accent separately, `❤ ` default, then `́` cyan: the
/// `SGR` between the space and the mark must not break the grapheme. Each accent
/// attaches to its space, never the following `❤`.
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

/// Composing base's combining mark must be split by a ZWSP placeholder
/// parley otherwise composes e + U+0301 into the precomposed `é`, losing
/// the mark's separate glyph. A non-composing base, `◌`, CJK, symbols must
/// not be split: the ZWSP would break its GPOS mark anchor.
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

/// `!=` must stay two cells, `!` `=`: the `calt` programming ligature that
/// fuses it into a single `≠` glyph is disabled in `build_line_layout`.
#[test]
fn neq_ligature_stays_two_cells() {
    let (_, glyphs) = collect_mark_glyphs(b"!=");
    let cells: Vec<u8> = glyphs.iter().map(|g| g.2).collect();
    assert_eq!(cells, vec![1, 1], "`!=` must shape as two 1-cell glyphs (`!` `=`), not a ligature");
}

/// Same-char foreground boundary, syntax highlighting only run-splits, so
/// `..` + `.` stays a `period_period.liga` + a lone dot instead of three bare
/// dots.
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
    // The accent must survive both writes, raw paste + `SGR` echo and be
    // attached to the space's cell, not dropped or written as a separate
    // 1-cell char.
    assert!(text.contains('\u{301}'), "text={text:?}");
    let (glyphs, _cell_w) = rasterize_test_line(&text, &spans);
    // The accent must rasterize as a visible, non-1×0 Mask glyph.
    let accent = glyphs.iter().find(|g| is_outline(g) && g.size().y > 4.0);
    assert!(accent.is_some(), "no visible accent in {} glyphs", glyphs.len());
}

/// `❤ VS16 REP` renders two glyphs through the full cell-term path: the
/// VS16'd `❤`, 2 cells, color and the `REP`'d `❤`, 1 cell, color. The `REP`'d
/// `❤` must not be dropped, overlap the first, or vanish.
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

/// Pi's selection redraw recolors the first emoji with a truecolor fg/bg
/// swap and leaves the cursor on the next cell. The block cursor must not
/// tint the next emoji, a color glyph: that was the "emoji jitter" during
/// a plain drag in Pi.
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

    // Select the first emoji the way pi does: redraw it with a truecolor
    // fg/bg swap, leaving the cursor on the next emoji, `👩`.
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

/// `/>` forms Lilex's `slash_greater` ligature, so a red `>` next to a black
/// `/` must break it, otherwise the slash collapses into a zero-size spacer
/// and the red arrow overlaps its cell. `-/>` with `-`/`>` red and `/` default
/// must keep `/` a lone, full-height, default-colored glyph.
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

    // Three separate rendered glyphs; the middle slash is default-colored and
    // full-height, not a collapsed `slash_greater` spacer.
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

/// A non-ASCII base cell preceded by an ASCII cell must not gain a ZWSP: the
/// separator only belongs between two non-ASCII cells. The first Lao/Thai
/// char after a space used to gain a ZWSP, isolating it on both sides and
/// collapsing the run.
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

/// A Thai preposed vowel, `เ` must stay with its base, not gain a ZWSP: the
/// `joins_following_base` rule drives the grapheme separator, and the Thai
/// `เ`-`ไ` range was previously missing.
#[test]
fn thai_preposed_vowel_keeps_its_base() {
    let (text, _) = type_cell_spans("เก".as_bytes());
    assert_eq!(text, "เก", "preposed เ must not be ZWSP-split from its base");
}
