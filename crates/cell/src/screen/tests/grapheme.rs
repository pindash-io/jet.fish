// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Grapheme widths and mark attachment as the write path computes them.

use vtty::{ColorId, DEFAULT_FG_ID, MouseButton, Parser, Perform as _};

use super::*;

#[test]
fn combining_vs_spacing_acute_cell_width() {
    // U+0301 combining acute: zero-width, attaches to the base, cursor stays.
    let s = parse("e\u{301} i".as_bytes(), 10);
    assert_eq!(s.cursor_col(), 3, "e + ́ + space + i = 3 cells");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 3);
    assert_eq!(cells.combining(0), Some("\u{301}"));

    // U+00B4 acute, spacing: its own 1-cell glyph, cursor advances.
    let s = parse("e\u{00B4} i".as_bytes(), 10);
    assert_eq!(s.cursor_col(), 4, "e + ´ + space + i = 4 cells");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 4);
    assert_eq!(cells.combining(0), None);
    assert_eq!(cells[1].ch(), '\u{00B4}');

    // U+0060 grave accent, backtick: also a spacing modifier, 1 cell.
    let s = parse("e\u{60} i".as_bytes(), 10);
    assert_eq!(s.cursor_col(), 4, "e + ` + space + i = 4 cells");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 4);
    assert_eq!(cells.combining(0), None);
    assert_eq!(cells[1].ch(), '`');
}

#[test]
fn pending_width_cache_tracks_the_per_char_sum() {
    // The flush fast path reads `PendingRun.width`; every width push must
    // keep the cache in lockstep. Only non-ASCII chars buffer into `pending`.
    // direct), so feed a pure CJK + emoji + combining-mark run. No
    // ZWJ/VS16/space+mark, so the SIMD batched path leaves `!dfa` and the
    // cached sum is the rendered width.
    let mut s = CellScreen::new(Grid::new(80, 0));
    let mut parser = Parser::new();
    parser.advance(&mut s, "水🚀水\u{301}".as_bytes());
    let sum: usize = s.pending.widths.iter().map(|&w| w as usize).sum();
    assert_eq!(s.pending.width, sum, "cached width must equal the per-char sum");
    assert_eq!(
        s.pending.widths.len(),
        s.pending.text.chars().count(),
        "per-char widths must stay in lockstep with the text"
    );
    assert!(!s.pending.dfa, "fixture must stay on the derivable-width fast path");
    assert_eq!(s.pending.width, (2 + 2 + 2));
    let expected = s.pending.width;
    s.flush();
    let cells = s.visible_cells_at(0);
    let width: usize = cells.cells.iter().map(|c| c.width() as usize).sum();
    assert_eq!(width, expected, "flush must write the cached run width");
}

#[test]
fn mark_on_space_and_mark_on_letter_cursor() {
    // Mark on a space: the mark combines with the space, 0 cells, so the
    // cursor stays after the space.
    let s = parse("the \u{301}".as_bytes(), 10);
    assert_eq!(s.cursor_col(), 4, "t+h+e+space = 4 cells (mark 0-cell)");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 4);
    assert_eq!(cells.combining(3), Some("\u{301}"));

    // Mark on a letter: the mark combines with 'e', cursor stays after 'e'.
    let s = parse("the\u{301}".as_bytes(), 10);
    assert_eq!(s.cursor_col(), 3, "t+h+e = 3 cells (mark 0-cell)");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 3);
    assert_eq!(cells.combining(2), Some("\u{301}"));

    // A mark typed with a different `SGR` color still combines with the base,
    // the shell echo colors the accent separately: it must not become a
    // standalone cell.
    let s = parse(b"\x1b[91mthe\x1b[39m \x1b[36m\xcc\x81\x1b[39m", 10);
    assert_eq!(s.cursor_col(), 4, "colored mark must stay 0-cell");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 4);
    assert_eq!(cells.combining(3), Some("\u{301}"));

    // A base char printed after the styled mark, same default pen merges back into
    // the cluster: it must keep the default pen, not the mark's accent color, the
    // per-char styles record is positional, not "marks are the trailing chars".
    let s = parse(b"a\x1b[31m\xcc\x81\x1b[0mb", 10);
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 2, "a + b");
    assert_eq!(cells[0].ch(), 'a');
    assert_eq!(cells.combining(0), Some("\u{301}"));
    assert_eq!(cells[1].ch(), 'b');
    assert_eq!(
        cells[1].attrs(&s.styles).fg(),
        DEFAULT_FG_ID,
        "b after the red mark must stay default"
    );

    // Move the cursor onto the base `e`, cha 3 = 0-indexed col 2: the
    // mark's base cell: a space in the first case, the letter `e` in the
    // second: must not be removed, and the mark must stay attached.
    let s = parse(b"the \xcc\x81\x1b[3G", 10);
    assert_eq!(s.cursor_col(), 2, "cursor onto the e");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 4, "space base must survive the cursor move");
    assert_eq!(cells.combining(3), Some("\u{301}"));

    let s = parse(b"the\xcc\x81\x1b[3G", 10);
    assert_eq!(s.cursor_col(), 2, "cursor onto the e");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 3, "letter base must survive the cursor move");
    assert_eq!(cells.combining(2), Some("\u{301}"));
}

#[test]
fn alt_screen_mark_on_space_and_letter_cursor() {
    // Mark on a space, alt screen.
    let s = parse(b"\x1b[?1049hthe \xcc\x81", 10);
    assert_eq!(s.cursor_col(), 4);
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 4);
    assert_eq!(cells.combining(3), Some("\u{301}"));

    // Mark on a letter, alt screen.
    let s = parse(b"\x1b[?1049hthe\xcc\x81", 10);
    assert_eq!(s.cursor_col(), 3);
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 3);
    assert_eq!(cells.combining(2), Some("\u{301}"));

    // Cursor onto the base `e`, alt screen: the base cell is preserved and
    // the mark stays attached.
    let s = parse(b"\x1b[?1049hthe \xcc\x81\x1b[3G", 10);
    assert_eq!(s.cursor_col(), 2, "cursor onto the e");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 4, "space base must survive the cursor move");
    assert_eq!(cells.combining(3), Some("\u{301}"));

    let s = parse(b"\x1b[?1049hthe\xcc\x81\x1b[3G", 10);
    assert_eq!(s.cursor_col(), 2, "cursor onto the e");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 3, "letter base must survive the cursor move");
    assert_eq!(cells.combining(2), Some("\u{301}"));
}

#[test]
fn wide_char_counts_two_cells() {
    let s = parse("a界b\n".as_bytes(), 80);
    assert_eq!(s.line_text(0), "a界b");
    assert_eq!(s.lines[0].len(), 4); // 'a' + '界'(2) + 'b'
}

#[test]
fn vs16_widens_emoji_to_two_cells() {
    // U+26A0 `⚠` is width 1, but with U+FE0F VS16 it's emoji-presentation
    // and must occupy two cells, Apple Color Emoji renders it wide.
    let s = parse("⚠️x\n".as_bytes(), 80);
    assert_eq!(s.line_text(0), "⚠\u{fe0f}x"); // VS16 kept in the cluster
    assert_eq!(s.lines[0].len(), 3); // ⚠(2) + x(1)
}

#[test]
fn lone_skin_tone_modifier_is_a_two_cell_swatch() {
    // A lone U+1F3FB is a 2-cell swatch, matching the width model; an
    // attached one, `👍🏻` stays zero-width inside the base's 2 cells.
    let s = parse("🏻x\n".as_bytes(), 80);
    assert_eq!(s.line_text(0), "🏻x");
    assert_eq!(s.lines[0].len(), 3, "lone 🏻 advances 2 + x 1");

    let s = parse("a🏻b\n".as_bytes(), 80);
    assert_eq!(s.line_text(0), "a🏻b");
    assert_eq!(s.lines[0].len(), 4, "a + 🏻(2) + b");

    let s = parse("👍🏻x\n".as_bytes(), 80);
    assert_eq!(s.lines[0].len(), 3, "👍(2) + attached 🏻(0) + x");
}

#[test]
fn skin_tones_attach_to_modifier_bases() {
    // `☝`, U+261D is text-default 1 cell alone; a skin tone forces the emoji
    // presentation, 2 cells and stays zero-width, for every shade.
    let s = parse("☝x\n".as_bytes(), 80);
    assert_eq!(s.line_text(0), "☝x");
    assert_eq!(s.lines[0].len(), 2, "☝(1) + x");

    for skin in ['\u{1F3FB}', '\u{1F3FC}', '\u{1F3FD}', '\u{1F3FE}', '\u{1F3FF}'] {
        let text = format!("☝{skin}x\n");
        let s = parse(text.as_bytes(), 80);
        assert_eq!(s.lines[0].len(), 3, "☝{skin}(2) + x");
    }
}

#[test]
fn utf8_split_across_chunks_is_reassembled() {
    let (mut screen, mut parser) = fresh(80);
    // U+2554 `╔` is E2 95 94: split after the first two bytes.
    parser.advance(&mut screen, b"ab\xe2\x95");
    parser.advance(&mut screen, b"\x94cd");
    screen.flush();
    assert_eq!(screen.line_text(0), "ab╔cd");
}

#[test]
fn utf8_mouse_flag_enables_utf8_encoding() {
    // Cx = 100 + 1 + 32 = 133 = U+0085: UTF-8 `C2 85`.
    let s = parse(b"\x1b[?1002h\x1b[?1005h", 80);
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 100, 0, true).as_deref(),
        Some(&b"\x1b[M \xc2\x85!"[..])
    );
    // Without 1005 the same coordinate truncates to a single `0x85` byte.
    let s = parse(b"\x1b[?1002h", 80);
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 100, 0, true).as_deref(),
        Some(&b"\x1b[M \x85!"[..])
    );
}

#[test]
fn ich_into_wide_trailer_clears_glyph_and_preserves_bg() {
    // `ICH` at a wide char's second cell must not split the glyph: both halves
    // clear to the current pen, bg-preserving, matching xterm.
    let mut s = screen(6, 3);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b[48;5;1m");
    p.advance(&mut s, "\u{1f310}".as_bytes()); // 🌐 width 2
    p.advance(&mut s, b"\x1b[1;2H"); // cursor on the trailer
    p.advance(&mut s, b"\x1b[@"); // `ICH` 1
    s.flush();
    let line = &s.lines[0];
    let Line::Cells(cells) = line else {
        panic!("line not materialized");
    };
    assert!(!cells.is_empty());
    for c in cells {
        assert_eq!(c.width(), 1, "no width-2 lead may survive the split");
        assert_eq!(c.attrs(&s.styles).bg(), ColorId(1), "inserted blanks keep the bg");
        assert_eq!(c.ch(), ' ', "cleared glyph is the blank placeholder");
    }
}

#[test]
fn erase_line_preserves_bg_on_wide_char_partner() {
    // `EL`-0 at a wide char's trailer must clear the lead cell with the current
    // bg too, not a default blank, otherwise a colored
    // erase leaves a 1-cell hole where the wide char was.
    let mut screen = screen(6, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[48;5;1m");
    p.advance(&mut screen, "\u{1f310}".as_bytes()); // 🌐 width 2, bg=1
    p.advance(&mut screen, b"\x1b[1;2H"); // cursor on the trailer
    p.advance(&mut screen, b"\x1b[K"); // `EL`-0
    screen.flush();
    let Line::Cells(cells) = &screen.lines[0] else {
        panic!("line not materialized");
    };
    for (i, c) in cells.iter().enumerate() {
        assert_eq!(c.attrs(&screen.styles).bg(), ColorId(1), "cell {i} keeps the bg");
        assert_eq!(c.width(), 1, "no width-2 lead survives");
    }
}

#[test]
fn decsca_protects_wide_char_continuation() {
    // A `DECSCA`-protected wide glyph's continuation cell, `Cell::Nul`
    // inherits the lead's protection bit, so selective erase skips both
    // halves: erasing the unprotected trailer would otherwise blank the
    // protected lead via `clear_wide_cells`.
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[1\"q"); // `DECSCA` protect
    p.advance(&mut screen, "\u{6CF3}".as_bytes()); // 泳 (width 2, protected)
    screen.flush();
    // Selective erase, `DECSEL` `EL`-2 skips the protected wide glyph.
    p.advance(&mut screen, b"\x1b[?2K");
    screen.flush();
    assert_eq!(
        screen.line_text(0).trim_end(),
        "\u{6CF3}",
        "protected wide glyph survives selective erase"
    );
    // A normal `EL`-2 clears it, protection is ignored.
    p.advance(&mut screen, b"\x1b[2K");
    screen.flush();
    assert!(screen.line_text(0).trim().is_empty());
}

#[test]
fn british_charset_maps_hash_to_pound() {
    // `ESC ( A` designates the British charset: `#` renders as `£`.
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b(Aabc#def");
    screen.flush();
    assert!(screen.line_text(0).contains('£'), "hash mapped to pound");
    assert!(screen.line_text(0).contains("abc"), "other chars unchanged");
}

#[test]
fn wide_char_wraps_at_decsldrm_right_margin() {
    // A wide glyph with one cell left in the `DECSLRM` region wraps to the next
    // line's left margin, the wrap-first behavior, no split glyph.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s\x1b[4G"); // `DECSLRM` 4..8, `CHA` to left margin
    p.advance(&mut screen, b"abcd"); // cols 4..7, cursor at the margin
    p.advance(&mut screen, "\u{1f310}".as_bytes()); // 🌐 width 2 (one cell left)
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "   abcd", "no split glyph");
    assert_eq!(screen.line_text(1).trim_end(), "   🌐", "wide glyph on the next line");
}

#[test]
fn wide_char_with_autowrap_off_is_dropped() {
    // `DECAWM` reset: a wide glyph with one cell left is dropped, not written
    // overflowing the right margin.
    let mut screen = screen(5, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?7labcd"); // autowrap off, "abcd" fills cols 0..3
    p.advance(&mut screen, "\u{1f310}".as_bytes()); // 🌐 width 2 (one cell left)
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "abcd", "wide glyph dropped");
    assert_eq!(screen.line_text(1).trim_end(), "", "no overflow written");
}

#[test]
fn space_then_two_marks_first_is_standalone() {
    // `佞🸏  ̠ｶ` is a space followed by two combining minus signs. The first mark
    // must occupy its own cell, as a visible base for the second, which attaches
    // to it. That is the nvim/fish statusline shape: the first mark renders left
    // of `ｶ` rather than below the space.
    let mut s = screen(12, 2);
    send(&mut s, "佞\u{1FE0F} \u{0320}\u{0320}\u{FF76}".as_bytes());
    assert_eq!(s.cursor_col(), 6, "6 cells: 2+1+1+1+0+1");
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.cells[3].ch(), '\u{0320}', "first mark is standalone");
    assert_eq!(cells.combining(3), Some("\u{0320}"), "second mark attaches to it");
    assert_eq!(cells.cells[2].ch(), ' ', "the space stays a plain space");
    assert_eq!(cells.cells[4].ch(), 'ｶ');
}

#[test]
fn sgr_split_mark_attaches_to_space() {
    // The fish echo: `佞🸏  ̠ｶ` with the mark colored separately, `SGR` 36 cyan.
    // The `SGR` splits the mark into its own write; it must still attach to the
    // second space, not the stale `ｶ`, the at cell left by the previous echo.
    let mut s = screen(20, 2);
    let mut p = Parser::new();
    p.advance(&mut s, b"\xce\xbb "); // prompt: λ + space
    p.advance(&mut s, b"\xe4\xbd\x9e\xf0\x9f\xb8\x8f  \xcc\xa0\xef\xbd\xb6\r\x1b[7C");
    p.advance(
        &mut s,
        b"\x1b[5D\x1b[91m\xe4\xbd\x9e\xf0\x9f\xb8\x8f\x1b[39m  \x1b[36m\xcc\xa0\xef\xbd\xb6\x1b[39m\r\x1b[7C",
    );
    s.flush();
    let cells = s.visible_cells_at(0);
    let n = cells.cells.len();
    assert!(
        cells.combining(n - 2).is_some_and(|cm| cm.contains('\u{0320}')),
        "the mark must attach to the space before ｶ, cells={cells:?}"
    );
}

#[test]
fn unassigned_string_consistent_across_cursor_and_selection() {
    // `佞🸏  ̠ｶ`: cursor advance, cell grid, and selection all derive from
    // the same `cell_widths` DFA, `🸏` = 1, EAW Neutral: 6 cells, and a
    // full-line selection round-trips the original 6 chars.
    let mut s = screen(20, 2);
    send(&mut s, "佞\u{1FE0F}  \u{0320}ｶ".as_bytes());
    assert_eq!(s.cursor_col(), 6, "2 + 1 + 1 + 1 + 0 + 1");
    let cells = s.visible_cells_at(0);
    let grid_width: usize = cells.cells.iter().map(|c| c.width() as usize).sum();
    assert_eq!(grid_width, 6, "grid and cursor agree");
    assert_eq!(
        s.selection_text(CellPoint { col: 0, line: 0 }, CellPoint { col: 5, line: 0 }),
        "佞\u{1FE0F}  \u{0320}ｶ"
    );
}

#[test]
fn zwj_family_is_one_selectable_and_deletable_unit() {
    let fam = "👨\u{200d}👩";
    let mut s = screen(20, 2);
    send(&mut s, format!("x{fam}y").as_bytes());

    // Storage: one wide cell, width 2 carrying the whole family, so the
    // line text round-trips the original bytes.
    let cells = s.visible_cells_at(0);
    assert_eq!(
        cells.cells.iter().map(|c| (c.ch(), c.width())).collect::<Vec<_>>(),
        vec![('x', 1), ('👨', 2), ('y', 1)],
        "the family must be one 2-cell grapheme"
    );
    assert_eq!(s.line_text(0), format!("x{fam}y"));

    // Selecting either half copies the whole family.
    assert_eq!(s.selection_text(CellPoint { col: 1, line: 0 }, CellPoint { col: 1, line: 0 }), fam);
    assert_eq!(s.selection_text(CellPoint { col: 2, line: 0 }, CellPoint { col: 2, line: 0 }), fam);
    assert_eq!(s.selection_text(CellPoint { col: 1, line: 0 }, CellPoint { col: 2, line: 0 }), fam);

    // `DCH` on either half removes the whole family, not just one cell. The
    // split wide glyph leaves one blank behind.
    let dch = |col: usize| -> String {
        let mut s = CellScreen::new(Grid::new(20, 0));
        s.set_rows(2);
        send(&mut s, format!("x{fam}y").as_bytes());
        send(&mut s, format!("\x1b[{col}G\x1b[P").as_bytes());
        s.line_text(0)
    };
    assert_eq!(dch(2), "x y", "DCH on the leading cell drops the family");
    assert_eq!(dch(3), "x y", "DCH on the second cell drops the family");

    // `ECH` on the second cell blanks the whole family.
    let mut s2 = screen(20, 2);
    let mut p2 = Parser::new();
    p2.advance(&mut s2, format!("x{fam}y").as_bytes());
    s2.flush();
    p2.advance(&mut s2, b"\x1b[3G\x1b[X");
    s2.flush();
    assert_eq!(s2.line_text(0), "x  y", "ECH on the second cell blanks the whole family");
}

#[test]
fn separate_emoji_are_individual_units() {
    let sep = "👨👩";
    let mut s = screen(20, 2);
    send(&mut s, format!("x{sep}y").as_bytes());

    // Storage: two wide cells, each width 2, not one merged 4-cell glyph.
    let cells = s.visible_cells_at(0);
    assert_eq!(
        cells.cells.iter().map(|c| (c.ch(), c.width())).collect::<Vec<_>>(),
        vec![('x', 1), ('👨', 2), ('👩', 2), ('y', 1)],
        "separate emoji must stay two 2-cell graphemes"
    );
    assert_eq!(s.cursor_col(), 6, "1 + 2 + 2 + 1 cells");

    // Selection is individual: the man's cells copy only `👨`, the woman's
    // cells copy only `👩`.
    assert_eq!(
        s.selection_text(CellPoint { col: 1, line: 0 }, CellPoint { col: 1, line: 0 }),
        "👨"
    );
    assert_eq!(
        s.selection_text(CellPoint { col: 2, line: 0 }, CellPoint { col: 2, line: 0 }),
        "👨"
    );
    assert_eq!(
        s.selection_text(CellPoint { col: 3, line: 0 }, CellPoint { col: 3, line: 0 }),
        "👩"
    );
    assert_eq!(
        s.selection_text(CellPoint { col: 4, line: 0 }, CellPoint { col: 4, line: 0 }),
        "👩"
    );
    assert_eq!(s.selection_text(CellPoint { col: 1, line: 0 }, CellPoint { col: 4, line: 0 }), sep);

    // `DCH` removes one glyph at a time, never both.
    let dch = |col: usize| -> String {
        let mut s = CellScreen::new(Grid::new(20, 0));
        s.set_rows(2);
        send(&mut s, format!("x{sep}y").as_bytes());
        send(&mut s, format!("\x1b[{col}G\x1b[P").as_bytes());
        s.line_text(0)
    };
    // `DCH` on the man, leading or continuation leaves the woman intact.
    assert_eq!(dch(2), "x 👩y", "DCH on 👨 must leave 👩");
    assert_eq!(dch(3), "x 👩y", "DCH on 👨's second cell leaves 👩");
    // `DCH` on the woman leaves the man intact.
    assert_eq!(dch(4), "x👨 y", "DCH on 👩 must leave 👨");

    // `ECH` on the man blanks only the man, not the woman.
    let mut s2 = screen(20, 2);
    let mut p2 = Parser::new();
    p2.advance(&mut s2, format!("x{sep}y").as_bytes());
    s2.flush();
    p2.advance(&mut s2, b"\x1b[2G\x1b[X");
    s2.flush();
    assert_eq!(s2.line_text(0), "x  👩y", "ECH on 👨 blanks only 👨");
}

#[test]
fn regional_indicator_pair_merges_to_one_flag() {
    // Two regional indicators form one flag, 2 cells, never two 2-cell
    // chars, the `emoji_fast_width` path must route ri pairs to the DFA.
    let s = parse("🇦🇺".as_bytes(), 10);
    let cells = s.visible_cells_at(0);
    assert_eq!(
        cells.cells.iter().map(|c| (c.ch(), c.width())).collect::<Vec<_>>(),
        vec![('🇦', 2)],
        "an RI pair must merge into one 2-cell flag"
    );
    assert_eq!(s.cursor_col(), 2, "a flag is 2 cells");

    // A lone ri is 2 cells; a flag followed by a lone ri is 2 + 2.
    let s = parse("🇦🇺🇧".as_bytes(), 10);
    assert_eq!(s.cursor_col(), 4, "flag (2) + lone RI (2)");
}

#[test]
fn plain_mark_past_content_attaches_to_space_base() {
    // A plain combining mark one cell past the content: the append path,
    // `write_at_cursor`-to-`append_run` converts the last blank cell to a
    // space base, matching `set_cell`'s mid-line mark, the `be59b297` fix.
    // Without this the two paths disagreed, the append path dropped the mark.
    let mut s = screen(80, 25);
    s.print_bytes(b"B");
    s.csi_dispatch(&[], 0, &[], b'S');
    s.print('\u{301}');
    s.flush();
    // The mark landed on the row, scrolled up as a space + mark.
    let text: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
    assert!(text.contains('\u{301}'), "the plain mark must attach to the space base, got {text:?}");
}
