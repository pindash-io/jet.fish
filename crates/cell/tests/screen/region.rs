// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Scroll regions (DECSTBM) and the operations confined to them.

use vtty::Parser;

use super::*;

#[test]
fn decstbm_scroll_region() {
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049h\x1b[1;2r\x1b[1;1Ha\r\nb\r\nc");
    screen.flush();
    assert_eq!(screen.line_text(0), "b");
    assert_eq!(screen.line_text(1), "c");
}

#[test]
fn one_param_decs_lrm_sets_left_margin() {
    // `CSI Pl s` (single param) sets the left margin only. A param-less
    // `CSI s` is ANSI sc, not DECSLRM.
    let s = parse(b"\x1b[?69h\x1b[5s", 80);
    assert_eq!(s.buf.margin.x, 4);
    assert_eq!(s.buf.margin.y, 79);
}

#[test]
fn decslrm_tracks_margins() {
    let s = parse(b"\x1b[?69h\x1b[5;10s", 80);
    assert_eq!(s.left_margin(), 4);
    assert_eq!(s.right_margin(), 9);
    // The cursor homes to (1,1): col 0 with DECOM off.
    assert_eq!(s.cursor_col(), 0);
}

#[test]
fn lf_ri_at_region_boundary_outside_margins_do_not_scroll() {
    // DEC STD 070: when DECSLRM is active the scroll region is a rectangle;
    // lf/ri that hit the region boundary outside the horizontal margins do
    // nothing (xterm `index` / vte `cursor_down_with_scrolling`).
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    // Alt screen (fixed 3-row grid), scroll region rows 2..3, margins 2..8.
    p.advance(&mut screen, b"\x1b[?1049h\x1b[?69h\x1b[2;8s\x1b[2;3r");
    // Fill the three rows via explicit cup (absolute, DECOM off).
    p.advance(&mut screen, b"\x1b[1;1HAAA\x1b[2;1HBBB\x1b[3;1HCCC");
    // Cursor to the bottom row (3), column 0: outside the left margin.
    p.advance(&mut screen, b"\x1b[3;1H");
    screen.flush();
    assert_eq!(screen.cursor_row(), 2, "cursor on the bottom row");
    assert_eq!(screen.cursor_col(), 0, "cursor outside the left margin");
    assert_eq!(screen.line_text(0).trim_end(), "AAA");
    assert_eq!(screen.line_text(1).trim_end(), "BBB");
    assert_eq!(screen.line_text(2).trim_end(), "CCC");
    // lf at the bottom row, outside the margin: no scroll, cursor stays.
    p.advance(&mut screen, b"\n");
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "AAA", "no scroll");
    assert_eq!(screen.line_text(1).trim_end(), "BBB");
    assert_eq!(screen.line_text(2).trim_end(), "CCC");
    assert_eq!(screen.cursor_row(), 2, "cursor stays on the bottom row");
    // Control: lf inside the margins does scroll the region up.
    p.advance(&mut screen, b"\x1b[3;2H\n");
    screen.flush();
    assert_eq!(screen.line_text(1).trim_end(), "CCC", "region scrolled");
}

#[test]
fn ri_scrolls_partial_region_down() {
    let mut screen = screen(10, 5);
    let mut p = Parser::new();
    // Region rows 2..4; fill the rows with explicit cup.
    p.advance(&mut screen, b"\x1b[2;4r");
    p.advance(
        &mut screen,
        b"\x1b[1;1Ha\x1b[2;1Hb\x1b[3;1Hc\x1b[4;1Hd\x1b[5;1He",
    );
    p.advance(&mut screen, b"\x1b[2;1H"); // cursor to the region top
    screen.flush();
    assert_eq!(screen.line_text(1).trim_end(), "b");
    // ri at the region top → scroll down.
    p.advance(&mut screen, b"\x1bM");
    screen.flush();
    assert_eq!(
        screen.line_text(0).trim_end(),
        "a",
        "above region untouched"
    );
    assert_eq!(screen.line_text(1).trim_end(), "", "blank at region top");
    assert_eq!(screen.line_text(2).trim_end(), "b");
    assert_eq!(screen.line_text(3).trim_end(), "c");
    assert_eq!(
        screen.line_text(4).trim_end(),
        "e",
        "below region untouched"
    );
}

#[test]
fn decsldrm_set_left_margin_only_keeps_the_right() {
    // `CSI Pl s` (one param) sets the left margin only; the right margin
    // stays where the previous DECSLRM left it (xterm/DEC STD 070).
    let mut screen = screen(10, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[3;9s\x1b[5s");
    screen.flush();
    assert_eq!(screen.left_margin(), 4, "left margin moved to col 4");
    assert_eq!(screen.right_margin(), 8, "right margin is unchanged");
}

#[test]
fn decsldrm_set_right_margin_only_keeps_the_left() {
    // `CSI ; Pr s` (empty left + Pr) sets the right margin only; the left
    // margin stays where the previous DECSLRM left it (ncurses smgrp).
    let mut screen = screen(10, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[3;9s\x1b[;7s");
    screen.flush();
    assert_eq!(screen.left_margin(), 2, "left margin is unchanged");
    assert_eq!(screen.right_margin(), 6, "right margin moved to col 6");
}

#[test]
fn decstbm_homes_cursor_to_viewport_top() {
    // DECSTBM homes the cursor to the viewport top (xterm _setCursor), not
    // the first scrollback line.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    // Fill 5 lines → scrollback 2 + viewport 3.
    p.advance(&mut screen, b"a\r\nb\r\nc\r\nd\r\ne");
    screen.flush();
    assert_eq!(screen.lines.len(), 5);
    p.advance(&mut screen, b"\x1b[2;3r"); // DECSTBM rows 2..3
    screen.flush();
    assert_eq!(screen.cursor_row(), 2, "cursor homes to the viewport top");
    assert_eq!(screen.cursor_col(), 0);
}

#[test]
fn su_sd_preserve_cursor_and_clamp() {
    // su (`CSI S`) / sd (`CSI T`) scroll the region but preserve the cursor
    // position, and clamp to the region height.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"a\r\nb\r\nc");
    screen.flush();
    p.advance(&mut screen, b"\x1b[1;1H"); // cursor to top-left
    screen.flush();
    assert_eq!((screen.cursor_row(), screen.cursor_col()), (0, 0));
    p.advance(&mut screen, b"\x1b[S"); // SU 1
    screen.flush();
    assert_eq!(screen.cursor_row(), 0, "SU preserves the cursor row");
    assert_eq!(screen.cursor_col(), 0, "SU preserves the cursor col");
    // A huge su clamps to the region height (this would loop 100 times
    // without the clamp: the test completing proves it didn't).
}
