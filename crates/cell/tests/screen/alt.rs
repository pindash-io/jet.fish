// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The alternate screen.
//!
//! Swap/restore, its fixed grid, and scroll regions.

use vtty::Parser;

use super::*;

#[test]
fn alt_screen_swaps_and_restores() {
    let s = parse(b"main\r\n\x1b[?1049halt\r\n\x1b[?1049lX", 80);
    // After leaving alt screen, the main screen ("main") is restored and
    // the cursor is back at its saved position (row 1), where X lands.
    assert_eq!(s.line_text(0), "main");
    assert_eq!(s.line_text(1), "X");
}

#[test]
fn alt_screen_1047_clears_on_exit_1049_on_entry() {
    // 1047 clears the alt screen on exit (not entry); 1049 clears on entry
    // (vte `switchScreenMode`).
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    // 1047: entering does not clear the alt screen.
    p.advance(&mut screen, b"\x1b[?47h"); // 47, preserve
    p.advance(&mut screen, b"\x1b[1;1Haaa");
    p.advance(&mut screen, b"\x1b[?47l"); // 47 leaves without clearing
    p.advance(&mut screen, b"\x1b[?1047h"); // 1047 re-enter
    screen.flush();
    assert_eq!(
        screen.line_text(0).trim_end(),
        "aaa",
        "1047 entry preserves the alt screen"
    );
    // 1047 exit clears.
    p.advance(&mut screen, b"\x1b[?1047l"); // 1047 leave → clear
    p.advance(&mut screen, b"\x1b[?1047h"); // re-enter
    screen.flush();
    assert_eq!(
        screen.line_text(0).trim(),
        "",
        "1047 exit clears the alt screen"
    );
    // 1049: entering clears the alt screen.
    p.advance(&mut screen, b"\x1b[?1049h");
    screen.flush();
    assert_eq!(
        screen.line_text(0).trim(),
        "",
        "1049 entry clears the alt screen"
    );
}

#[test]
fn alt_screen_scroll_region_keeps_fixed_grid() {
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    // Alt screen, scroll region rows 1-2 (row 3 untouched): the region
    // scrolls, so "one"/"two" scroll off and "three" lands on row 1.
    parser.advance(
        &mut screen,
        b"\x1b[?1049h\x1b[1;2r\x1b[1;1Hone\r\ntwo\r\nthree",
    );
    screen.flush();
    assert_eq!(screen.line_count(), 3); // fixed grid
    assert_eq!(screen.line_text(0), "two");
    assert_eq!(screen.line_text(1), "three");
    assert_eq!(screen.line_text(2), "");
}

#[test]
fn cud_positions_rows_in_fixed_alt_grid() {
    let mut screen = CellScreen::new(Grid::new(80, 25));
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049h");
    parser.advance(&mut screen, b"\x1b[H"); // CUP 1,1
    parser.advance(&mut screen, b"header");
    parser.advance(&mut screen, b"\x1b[1B\r"); // CUD 1 + CR
    parser.advance(&mut screen, b"item1");
    parser.advance(&mut screen, b"\x1b[1B\r"); // CUD 1 + CR
    parser.advance(&mut screen, b"item2");
    screen.flush();
    assert_eq!(screen.line_text(0), "header");
    assert_eq!(screen.line_text(1), "item1");
    assert_eq!(screen.line_text(2), "item2");
}

#[test]
fn autowrap_at_alt_bottom_scrolls_not_grows() {
    let mut screen = CellScreen::new(Grid::new(10, 25));
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049h");
    parser.advance(&mut screen, b"\x1b[25;1H"); // CUP bottom row
    parser.advance(&mut screen, b"abcdefghijklmnopqrstuvwxyz"); // wraps at 10
    screen.flush();
    assert_eq!(screen.line_count(), 25, "alt grid must stay fixed");
    // The wrapped tail landed on the bottom row (scrolled, not grown).
    assert_eq!(screen.line_text(24), "uvwxyz");
}

#[test]
fn clear_screen_in_alt_keeps_fixed_grid() {
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    // Alt screen, scroll region rows 1-3, then J=2 (clear) must not
    // shrink the grid: a later lf at the bottom scrolls within 3 rows.
    parser.advance(
        &mut screen,
        b"\x1b[?1049h\x1b[1;3r\x1b[2J\x1b[1;1Ha\r\nb\r\nc\r\nd",
    );
    screen.flush();
    assert_eq!(screen.line_count(), 3);
    // ED=2 clears to the current bg (spaces), so the overwritten lines
    // have trailing spaces.
    assert_eq!(screen.line_text(0).trim_end(), "b");
    assert_eq!(screen.line_text(1).trim_end(), "c");
    assert_eq!(screen.line_text(2).trim_end(), "d");
}

#[test]
fn alt_reenetr_does_not_clobber_saved_main() {
    // `?1049h` while already in the alt screen (via `?47h`) must clear the
    // alt grid, not re-save the alt lines as the saved main screen (the old
    // code lost the main content on exit).
    let mut screen = screen(10, 5);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"main");
    parser.advance(&mut screen, b"\x1b[?47h");
    parser.advance(&mut screen, b"alt");
    parser.advance(&mut screen, b"\x1b[?1049h"); // clear while already in alt
    parser.advance(&mut screen, b"cleared");
    parser.advance(&mut screen, b"\x1b[?1049l");
    screen.flush();
    assert!(!screen.is_alt());
    assert_eq!(screen.line_text(0), "main", "main screen preserved");
}

#[test]
fn alt_keyboard_flags_are_per_screen() {
    // Kitty keyboard flags must be per-screen (separate main/alt stacks).
    let mut screen = screen(10, 5);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[>3u"); // main flags = 3
    assert_eq!(screen.keyboard_flags(), 3);
    parser.advance(&mut screen, b"\x1b[?1049h");
    assert_eq!(screen.keyboard_flags(), 0, "alt starts with empty flags");
    parser.advance(&mut screen, b"\x1b[>1u"); // alt flags = 1
    assert_eq!(screen.keyboard_flags(), 1);
    parser.advance(&mut screen, b"\x1b[?1049l");
    assert_eq!(screen.keyboard_flags(), 3, "main flags restored");
}

#[test]
fn alt_leave_when_not_in_alt_is_noop() {
    // `?1049l` without a matching enter must not clobber the main screen.
    let mut screen = screen(10, 5);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"main");
    parser.advance(&mut screen, b"\x1b[?1049l"); // leave without entering
    screen.flush();
    assert!(!screen.is_alt());
    assert_eq!(screen.line_text(0), "main");
}

#[test]
fn decaln_fills_alt_screen_with_e() {
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049h\x1b#8");
    screen.flush();
    assert_eq!(screen.line_count(), 3);
    assert_eq!(screen.line_text(0), "E".repeat(80));
    assert_eq!(screen.line_text(2), "E".repeat(80));
}

#[test]
fn decaln_resets_margins_and_origin() {
    // DECALN (`ESC # 8`) fills with 'E' and resets the scroll region / margins
    // and origin mode.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[2;4r\x1b[4;8s\x1b[?6h"); // region + margins + DECOM
    screen.flush();
    assert!(screen.origin_mode());
    p.advance(&mut screen, b"\x1b#8");
    screen.flush();
    assert!(!screen.origin_mode(), "DECALN disables origin mode");
    assert_eq!(screen.left_margin(), 0);
    assert_eq!(screen.right_margin(), 9);
    assert_eq!(screen.line_text(0).trim_end(), "EEEEEEEEEE");
}
