// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor movement: `CR`/`LF`, autowrap, and movement over wide cells.

use jetfish_protocol::line_cell_width;
use vtty::Parser;

use super::*;

#[test]
fn crlf_and_autowrap() {
    let s = parse(b"abc\r\ndef\r\n", 80);
    assert_eq!(s.line_count(), 3);
    assert_eq!(s.line_text(0), "abc");
    assert_eq!(s.line_text(1), "def");
}

#[test]
fn cr_clears_wrap_pending() {
    // Fill the last column, wrap pending, then cr: the next char must
    // land on column 0 of the same line, not wrap. fish's
    // `abandon_line_string`, Ctrl-C prompt clearing depends on this.
    let s = parse(b"12345\rX", 5);
    assert_eq!(s.line_text(0), "X2345");
    assert_eq!(s.line_count(), 1);
}

#[test]
fn cub_left_arrow_moves_cursor_over_accent() {
    // The left arrow sends `CSI` D, `CUB`. After pasting `❤ ́❤ ́❤ ́`, 6 cells, the
    // cursor sits at col 6; one `CUB` must land it on col 5, the last space
    // carrying the accent, not stay put.
    let s = parse("❤ \u{301}❤ \u{301}❤ \u{301}\x1b[D".as_bytes(), 20);
    assert_eq!(s.cursor_col(), 5, "CUB must move the cursor left one cell");
    // The accent on the space at col 5 must still be there.
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.combining(5), Some("\u{301}"));
}

#[test]
fn bs_clears_wrap_pending() {
    // Backspace at the last column clears the pending wrap, fish uses `\x08` for
    // CursorLeft, then the char overwrites at col-1.
    let s = parse(b"12345\x08X", 5);
    assert_eq!(s.line_text(0), "123X5");
    assert_eq!(s.line_count(), 1);
}

#[test]
fn reverse_wrap_moves_to_previous_row() {
    // `DEC 45` + `DECAWM`: bs at the left margin wraps up to the previous
    // row's right margin, vtdn.dev mode45 semantics.
    let (mut screen, mut p) = fresh(5);
    p.advance(&mut screen, b"\x1b[?45h\x1b[?7h");
    // "12345" fills row 0 and wraps to row 1; "abc" at row 1 cols 0-2.
    p.advance(&mut screen, b"12345abc");
    screen.flush();
    assert_eq!(screen.cursor_row(), 1);
    assert_eq!(screen.cursor_col(), 3);
    // Four backspaces: (1,3)->(1,2)->(1,1)->(1,0)->reverse wrap (0,4).
    p.advance(&mut screen, b"\x08\x08\x08\x08");
    screen.flush();
    assert_eq!(screen.cursor_row(), 0);
    assert_eq!(screen.cursor_col(), 4);
}

#[test]
fn reverse_wrap_disabled_by_default() {
    // Without `?45h`, bs clamps at the left margin, no reverse wrap.
    let s = parse(b"\x1b[?7h12345abc\x08\x08\x08\x08", 5);
    assert_eq!(s.cursor_row(), 1);
    assert_eq!(s.cursor_col(), 0);
}

#[test]
fn c1_ind_nel_ri_match_esc_forms() {
    let mut s = screen(80, 24);
    s.cursor.x = 4;
    s.cursor.y = 1;
    // `IND` = index = `LF`: down one row, column kept.
    send(&mut s, &[0x84]);
    assert_eq!((s.cursor.x, s.cursor.y), (4, 2));
    // `NEL` = next line = `CR` + `LF`: down one row, column 0.
    send(&mut s, &[0x85]);
    assert_eq!((s.cursor.x, s.cursor.y), (0, 3));
    // `RI` = reverse index: up one row, column kept.
    send(&mut s, &[0x8d]);
    assert_eq!((s.cursor.x, s.cursor.y), (0, 2));
}

#[test]
fn c1_hts_sets_tab_stop() {
    let mut s = screen(80, 24);
    s.cursor.x = 4;
    send(&mut s, &[0x88]);
    s.cursor.x = 0;
    send(&mut s, b"\t");
    assert_eq!(s.cursor.x, 4, "tab advances to the stop set by 0x88");
}

#[test]
fn reverse_wrap_stops_at_unwrapped_row() {
    // `DEC 45`: bs at the left margin only crosses a soft-wrapped row boundary,
    // reverse wrap. `abc\r\n` leaves row 0 unwrapped.
    let (mut screen, mut p) = fresh(5);
    p.advance(&mut screen, b"\x1b[?45h\x1b[?7h");
    p.advance(&mut screen, b"abc\r\n");
    screen.flush();
    assert_eq!(screen.cursor_row(), 1);
    assert_eq!(screen.cursor_col(), 0);
    p.advance(&mut screen, b"\x08");
    screen.flush();
    assert_eq!(screen.cursor_row(), 1, "no wrap across an unwrapped row");
    assert_eq!(screen.cursor_col(), 0);
}

#[test]
fn extended_reverse_wrap_crosses_unwrapped_row() {
    // `DEC 1045` (`XTREVWRAP2`): bs at the left margin crosses any row, wrapped
    // or not, landing on the previous row's right margin.
    let (mut screen, mut p) = fresh(5);
    p.advance(&mut screen, b"\x1b[?1045h\x1b[?7h");
    p.advance(&mut screen, b"abc\r\n");
    screen.flush();
    assert_eq!(screen.cursor_row(), 1);
    assert_eq!(screen.cursor_col(), 0);
    p.advance(&mut screen, b"\x08");
    screen.flush();
    assert_eq!(screen.cursor_row(), 0);
    assert_eq!(screen.cursor_col(), 4);
}

#[test]
fn mid_line_edit_overwrites() {
    // Backspace, then overwrite mid-line.
    let s = parse(b"hello\x08X", 80);
    assert_eq!(s.line_text(0), "hellX");
}

#[test]
fn cursor_position_moves_into_existing_line() {
    let s = parse(b"abc\r\ndef\r\n\x1b[1;2HZ", 80);
    // Cursor home at row 1 col 2, 0-based 0,1, overwrite with 'Z'.
    assert_eq!(s.line_text(0), "aZc");
    assert_eq!(s.line_text(1), "def");
    assert_eq!(s.cursor_col(), 2);
    assert_eq!(s.cursor_row(), 0);
}

#[test]
fn rep_count_is_bounded() {
    let mut screen = screen(10, 5);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049hA\x1b[999999999b");
    screen.flush();
    assert_eq!(screen.lines.len(), 5, "alt grid stays fixed");
}

#[test]
fn decsc_decrc_restores_wrap_pending() {
    let (mut screen, mut parser) = fresh(10);
    parser.advance(&mut screen, b"0123456789"); // fills the last column
    screen.flush();
    assert!(screen.scratch.contains(Flags::WRAP_PENDING));
    parser.advance(&mut screen, b"\x1b7"); // `DECSC` saves the cursor (wrap on)
    parser.advance(&mut screen, b"\x1b[1;1H\x1b8"); // move away, then `DECRC`
    assert!(screen.scratch.contains(Flags::WRAP_PENDING), "DECRC restores the saved wrap state");
}

#[test]
fn cnl_cpl_hpr_vpr() {
    let s = parse(b"a\x1b[Eb\x1b[Fc\x1b[2ad\x1b[2ee", 80);
    // a; `CNL`-(0,1) b; `CPL`-(0,0) c overwrites a; hpr+2-col 3 d; vpr+2-row 2 e.
    assert_eq!(s.line_text(0), "c  d");
    assert_eq!(s.line_text(1), "b");
    assert_eq!(s.line_text(2), "    e");
}

#[test]
fn rep_repeats_last_char() {
    let s = parse(b"a\x1b[4bX", 80);
    // 'a' + repeat 'a' 4 times = "aaaaa", then X.
    assert_eq!(s.line_text(0), "aaaaaX");
}

#[test]
fn rep_persists_across_control_commands() {
    // `REP` repeats the last printed char even after intervening control commands,
    // xterm persists the repeat-char memory; only a new print or reset updates it.
    let s = parse(b"a\x1b[1m\x1b[1;2H\x1b[3b", 80);
    assert_eq!(s.line_text(0), "aaaa");
}

#[test]
fn tabs_forward_and_backward() {
    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, b"\x1b[I"); // `CHT` from col 0: 8
    screen.flush();
    assert_eq!(screen.cursor_col(), 8);
    parser.advance(&mut screen, b"\x1b[Z"); // `CBT`: 0
    screen.flush();
    assert_eq!(screen.cursor_col(), 0);
}

#[test]
fn ctc_tab_control() {
    // `CSI Ps W`: 0/1 set, 2/3 clear current, 4 clear right, 5 clear all.
    let (mut screen, mut parser) = fresh(80);
    // 0: set a tab at column 2, 0-based.
    parser.advance(&mut screen, b"\x1b[3G\x1b[0W");
    screen.flush();
    parser.advance(&mut screen, b"\x1b[H\x1b[I"); // `CHT`: next tab
    screen.flush();
    assert_eq!(screen.cursor_col(), 2);
    // 5: clear all tabs, then `CHT` hits the right margin, 79.
    parser.advance(&mut screen, b"\x1b[H\x1b[5W\x1b[I");
    screen.flush();
    assert_eq!(screen.cursor_col(), 79);
}

#[test]
fn hpa_backtick_aliases_cha() {
    // `HPA`, `CSI Ps ` is the backtick alias for cha, `CSI Ps G`.
    let s = parse(b"\x1b[5`", 80);
    assert_eq!(s.cursor_col(), 4, "HPA backtick moves to column 5 (0-based 4)");
}

#[test]
fn cht_cbt_noop_outside_margin_limit() {
    // `CHT`/`CBT` do nothing when the cursor is already at/outside the `DECSLRM`
    // limit.
    let (mut screen, mut parser) = fresh(10);
    parser.advance(&mut screen, b"\x1b[?69h\x1b[4;8s"); // margins 4..8
    screen.flush();
    // Cursor right of the right margin, col 9: `CHT` must not snap it back.
    parser.advance(&mut screen, b"\x1b[10G\x1b[I");
    screen.flush();
    assert_eq!(screen.cursor_col(), 9, "CHT no-op right of the margin");
    // Cursor left of the left margin, col 0: `CBT` must not snap it forward.
    parser.advance(&mut screen, b"\x1b[1G\x1b[Z");
    screen.flush();
    assert_eq!(screen.cursor_col(), 0, "CBT no-op left of the margin");
}

#[test]
fn decst8c_sets_tabs_every_8() {
    // `CSI ?5W` (`DECST8C`) sets tab stops every 8 columns: ultraviolet emits
    // it. `CHT` from col 0 then lands on col 8, 0-based.
    let (mut s, mut p) = fresh(40);
    p.advance(&mut s, b"\x1b[?5W\x1b[I");
    assert_eq!(s.cursor_col(), 8);
    // `CTC` `CSI 5W`, no `?`, still clears all tabs: `CHT` lands at the margin.
    let (mut s, mut p) = fresh(40);
    p.advance(&mut s, b"\x1b[5W\x1b[I");
    assert_eq!(s.cursor_col(), 39);
}

#[test]
fn vpa_resets_pending_wrap() {
    // `VPA`, `CSI d` is an explicit cursor move and must clear the pending-wrap
    // flag, so the next printable does not wrap to a new line.
    let mut screen = screen(3, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"abc"); // fills row 0 (cols 0..2): wrap_pending
    screen.flush();
    assert_eq!(screen.cursor_col(), 2);
    p.advance(&mut screen, b"\x1b[1d"); // `VPA` row 1 (keeps col 2)
    screen.flush();
    assert_eq!(screen.cursor_row(), 0);
    p.advance(&mut screen, b"X");
    screen.flush();
    // No wrap: X overwrites col 2, index 2, cursor stays on row 0.
    assert_eq!(screen.cursor_row(), 0);
    assert_eq!(screen.line_text(0), "abX");
}

#[test]
fn cuf_stops_at_decsldrm_right_margin() {
    // cuf, `CSI C` respects the `DECSLRM` right margin when inside the region,
    // right-margin relative.
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[2;6s"); // `DECSLRM` left 2, right 6
    screen.flush();
    assert_eq!(screen.cursor_col(), 0, "homing to col 0");
    p.advance(&mut screen, b"\x1b[99C"); // `CUF` huge
    screen.flush();
    assert_eq!(screen.cursor_col(), 5, "stops at the right margin, 0-based");
}

#[test]
fn carriage_return_respects_decsldrm_left_margin() {
    // cr moves to the `DECSLRM` left margin when the cursor is within the
    // region, not always to column 0.
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s"); // `DECSLRM` left 4, right 8
    p.advance(&mut screen, b"hello"); // cursor inside the region
    p.advance(&mut screen, b"\r");
    screen.flush();
    assert_eq!(screen.cursor_col(), 3, "CR returns to the left margin, 0-based");
    // Outside the region, left of the margin cr goes to the screen edge.
    p.advance(&mut screen, b"\x1b[1G\x1b[?6h"); // `CHA` col 0, `DECOM` on
    p.advance(&mut screen, b"\r");
    screen.flush();
    assert_eq!(screen.cursor_col(), 3, "DECOM CR also goes to the left margin");
}

#[test]
fn cub_and_bs_stop_at_decsldrm_left_margin() {
    // `CUB`/`BS` clamp to the `DECSLRM` left margin when the cursor starts inside
    // it, and to the screen edge when it starts left of it, xterm semantics.
    let mut screen = screen(20, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[5;10s"); // `DECSLRM` left 5, right 10
    p.advance(&mut screen, b"\x1b[1;7H"); // `CUP` col 7 (0-based 6)
    screen.flush();
    p.advance(&mut screen, b"\x1b[99D"); // `CUB` 99
    screen.flush();
    assert_eq!(screen.cursor_col(), 4, "CUB clamps to the left margin");
    p.advance(&mut screen, b"\x08"); // BS
    screen.flush();
    assert_eq!(screen.cursor_col(), 4, "BS stays at the left margin");
    // Left of the margin, `CUB` clamps to the screen edge.
    p.advance(&mut screen, b"\x1b[1;4H\x1b[99D"); // `CUP` col 4 (0-based 3)
    screen.flush();
    assert_eq!(screen.cursor_col(), 0, "left of the margin CUB hits col 0");
}

#[test]
fn ri_above_region_does_not_scroll() {
    // `RI` from above the scroll region moves up to the screen top and never
    // scrolls, `DEC STD 070` / xterm: scrolling only happens at the region top with
    // the cursor inside the `DECSLRM` margins.
    let mut screen = screen(10, 6);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[4;5r"); // `DECSTBM` rows 4-5
    p.advance(&mut screen, b"\x1b[3;1Hx"); // 'x' at row 3, above the region
    screen.flush();
    for _ in 0..10 {
        p.advance(&mut screen, b"\x1bM"); // `RI`
    }
    screen.flush();
    assert_eq!(screen.cursor_row(), 0, "cursor stops at the top");
    assert_eq!(screen.line_text(2), "x", "above-region row is not scrolled");
}

#[test]
fn cup_under_decom_is_relative_to_left_margin() {
    // Under `DECOM` + `DECSLRM`, cup's column is relative to the left margin,
    // left-margin relative, not absolute.
    let mut screen = screen(10, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s\x1b[?6h"); // `DECSLRM` 4..8 + `DECOM`
    screen.flush();
    p.advance(&mut screen, b"\x1b[2;2H"); // `CUP` row 2, col 2 (relative to margins)
    screen.flush();
    assert_eq!(screen.cursor_row(), 1, "row 1 of the region, 0-based");
    assert_eq!(screen.cursor_col(), 4, "col 1 of the region, 0-based");
}

#[test]
fn tab_stops_at_decsldrm_right_margin() {
    // ht, `\t` stops at the `DECSLRM` right margin when no tab stop lies within
    // the region.
    let mut screen = screen(20, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s"); // `DECSLRM` left 4, right 8
    screen.flush();
    assert_eq!(screen.cursor_col(), 0);
    p.advance(&mut screen, b"\t");
    screen.flush();
    assert_eq!(screen.cursor_col(), 7, "stops at the right margin, 0-based");
}

#[test]
fn cnl_moves_to_decsldrm_left_margin() {
    // `CNL`, `CSI E` = index + cr, so it lands on the `DECSLRM` left margin,
    // index + carriageReturn.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s"); // `DECSLRM` left 4, right 8
    p.advance(&mut screen, b"hello");
    p.advance(&mut screen, b"\x1b[E"); // `CNL`
    screen.flush();
    assert_eq!(screen.cursor_row(), 1, "moved down one row");
    assert_eq!(screen.cursor_col(), 3, "landed on the left margin");
}

#[test]
fn cha_under_decom_is_relative_to_left_margin() {
    // cha, `CSI G` / `HPA` are relative to the `DECSLRM` left margin under `DECOM`,
    // left-margin relative.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s\x1b[?6h"); // `DECSLRM` 4..8 + `DECOM`
    screen.flush();
    p.advance(&mut screen, b"\x1b[2G"); // `CHA` col 2 (relative to the margin)
    screen.flush();
    assert_eq!(screen.cursor_col(), 4, "col 2 of the region, 0-based");
}

#[test]
fn print_wraps_at_decsldrm_right_margin() {
    // Printing must wrap at the `DECSLRM` right margin, not at the screen
    // edge.
    let mut screen = screen(10, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s\x1b[4G"); // `DECSLRM` 4..8, `CHA` to left margin
    p.advance(&mut screen, b"hello world");
    screen.flush();
    // Each row holds 5 cells, cols 4..8, wrapping at the margin.
    assert_eq!(screen.line_text(0).trim_end(), "   hello");
    assert_eq!(screen.line_text(1).trim_end(), "    worl");
    assert_eq!(screen.line_text(2).trim_end(), "   d");
}

#[test]
fn cup_under_decom_clamps_to_region_bottom() {
    // cup/`VPA` under `DECOM` clamp to the scroll region bottom.
    let mut screen = screen(10, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[2;3r\x1b[?6h"); // region rows 2..3 + `DECOM`
    screen.flush();
    p.advance(&mut screen, b"\x1b[99;1H"); // `CUP` row 99 (clamps to the region)
    screen.flush();
    assert_eq!(screen.cursor_row(), 2, "clamped to the region bottom, 0-based");
}

#[test]
fn cup_decom_clamps_column_to_right_margin() {
    // cup/cha under `DECOM` clamp the column to the `DECSLRM` right margin,
    // right-margin clamp.
    let mut screen = screen(10, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s\x1b[?6h"); // `DECSLRM` 4..8 + `DECOM`
    screen.flush();
    p.advance(&mut screen, b"\x1b[1;99H"); // `CUP` col 99 (clamps to the margin)
    screen.flush();
    assert_eq!(screen.cursor_col(), 7, "clamped to the right margin, 0-based");
}

#[test]
fn a_line_longer_than_the_screen_keeps_its_tail() {
    // 157 columns, 189 characters: row 0 holds the first 157, row 1 the
    // remaining 32, then the newline lands the next output on row 2. A tail
    // that goes missing here is text loss at the autowrap boundary.
    const COLS: usize = 157;
    const TAIL: usize = 32;
    let line: String = (0..COLS + TAIL).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    let mut s = screen(COLS, 24);
    send(&mut s, line.as_bytes());
    send(&mut s, b"\r\nX");

    assert_eq!(s.line_text(0), &line[..COLS], "row 0 is the first screenful");
    assert_eq!(s.line_text(1).trim_end(), &line[COLS..], "row 1 holds the tail that wrapped");
    assert_eq!(s.line_text(2).trim_end(), "X", "the newline ends the line");
}

#[test]
fn a_full_row_followed_by_a_newline_leaves_the_next_row_free() {
    // Exactly `cols` characters: the cursor sits one past the margin, so the
    // next print wraps. A newline first must not consume that row.
    let mut s = screen(8, 4);
    send(&mut s, b"abcdefgh");
    send(&mut s, b"\r\nZ");
    assert_eq!(s.line_text(0), "abcdefgh");
    assert_eq!(s.line_text(1).trim_end(), "Z");
}

#[test]
fn an_erase_and_newline_after_a_wrapped_tail_do_not_cover_it() {
    // What the alacritty recording does at the end of a long line:
    // `EL 0` then `\r\r\n` then the command output. When the line's tail has
    // already wrapped onto the next row, the newline must move down from
    // *there*, or the output overwrites the tail.
    const COLS: usize = 157;
    let line: String = (0..COLS + 32).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    let mut s = screen(COLS, 24);
    send(&mut s, line.as_bytes());
    send(&mut s, b"\x1b[39m\x1b[K\r\r\n");
    send(&mut s, b"OUTPUT-OUTPUT-OUTPUT-OUTPUT-OUTPUT-OUTPUT");

    assert_eq!(s.line_text(1).trim_end(), &line[COLS..], "the wrapped tail is still on row 1");
    assert!(
        s.line_text(2).starts_with("OUTPUT-OUTPUT"),
        "the output follows on row 2, got {:?}",
        s.line_text(2)
    );
}

/// Arrow-left/right move the terminal cursor one cell at a time, tmux/fish
/// behavior: a composed cluster like `ทำ` is two cells, so the cursor visits
/// each cell, never skipping the trailing mark.
fn assert_arrow_steps_one_cell(text: &str) {
    let mut s = parse(text.as_bytes(), 80);
    let total = line_cell_width(text);
    assert_eq!(s.cursor_col(), total, "cursor starts at the end");
    for want in (0..total).rev() {
        send(&mut s, b"\x1b[D");
        assert_eq!(s.cursor_col(), want, "arrow-left lands on cell {want}");
    }
    for want in 1..=total {
        send(&mut s, b"\x1b[C");
        assert_eq!(s.cursor_col(), want, "arrow-right lands on cell {want}");
    }
}

#[test]
fn thai_arrow_left_right_moves_one_cell_at_a_time() {
    assert_arrow_steps_one_cell("ฉันกินกระจกได้ แต่มันไม่ทำให้ฉันเจ็บ");
}

#[test]
fn tibetan_arrow_left_right_moves_one_cell_at_a_time() {
    assert_arrow_steps_one_cell("ཤེལ་སྒོ་ཟ་ནས་ང་ན་གི་མ་རེད།");
}
