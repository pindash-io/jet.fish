// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use jetfish_engine::Lifecycle;
use jetfish_geometry::Grid;

use crate::CellScreen;

#[test]
fn set_theme_applies_to_both_buffers() {
    let (mut term, _tx) = super::bench_term();
    let mut ansi = [0_u32; 16];
    ansi[7] = 0x6f_6e_69;
    term.set_theme(&jetfish_color::Theme::themed(
        &ansi, None, None, None, None, None,
    ));
    // A full-screen TUI (btm/nvim) switches to the alt buffer; the themed
    // ANSI 7 must survive the switch (the old code themed only MAIN).
    term.0.parser.advance(&mut term.0.state, b"\x1b[?1049h");
    term.0.parser.advance(&mut term.0.state, b"\x1b[38;5;7m");
    assert_eq!(term.0.state.resolve_fg(&term.0.state.pen, 0, 0), 0x6f_6e_69);
}

#[test]
fn line_content_hash_is_style_sensitive_but_append_stable() {
    let mut screen = CellScreen::new(Grid::new(10, 0));
    screen.set_rows(3);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, b"hello\n");
    let plain = screen.lines[0].content_hash(&screen.text, screen.offset, &screen.styles);
    // Appending another line below must not change the first line's hash
    // (the frozen-scrollback property: off-viewport rows stay cached).
    parser.advance(&mut screen, b"world\n");
    assert_eq!(
        plain,
        screen.lines[0].content_hash(&screen.text, screen.offset, &screen.styles)
    );
    // Same text but styled red: the hash must change.
    parser.advance(&mut screen, b"\x1b[H\x1b[31mhello\x1b[0m");
    assert_ne!(
        plain,
        screen.lines[0].content_hash(&screen.text, screen.offset, &screen.styles)
    );
}

#[test]
fn content_line_count_excludes_trailing_blank_rows() {
    // The scrollable content height (and therefore the bottom-anchor
    // `content_overflows` flag) must exclude the prefilled blank rows.
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(5);
    let mut parser = vtty::Parser::new();
    // Two content lines, then the cursor on the next (blank) line.
    parser.advance(&mut screen, b"first\nsecond\n");
    screen.flush();
    assert_eq!(screen.content_line_count(), 2);

    // The cursor's empty last row is a trailing blank: it must not make
    // the content overflow the viewport (the missing-margin-top jitter).
    assert!(screen.line_count() > 2, "prefilled rows still counted raw");
}

#[test]
fn content_line_count_counts_blank_lines_inside_content() {
    // Only trailing blanks are excluded: an interior blank line is
    // content (it belongs to the scrollback).
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(4);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, b"a\n\nb\n");
    screen.flush();
    assert_eq!(screen.content_line_count(), 3);
}

#[test]
fn resize_growth_does_not_grow_scrollable_content() {
    // Growing the grid appends a blank padding row. The scrollable
    // content must not grow, or a bottom-anchored scrolled view shifts by
    // a whole line at each row boundary (the 2→3-line resize jump).
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(3);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, b"a\nb\n");
    screen.flush();
    assert_eq!(screen.content_line_count(), 2);
    screen.set_rows(4);
    assert_eq!(
        screen.content_line_count(),
        2,
        "grid grow must add padding, not scrollable content"
    );
    assert_eq!(screen.line_count(), 4, "raw rows still grow");
}

#[test]
fn winsize_signals_only_on_grid_changes() {
    // A pixel-only resize (same rows/cols) must not SIGWINCH the child;
    // a grid change must. MAIN and ALT share the rule: nvim reads the
    // size via TIOCGWINSZ, so signaling every pixel step is churn that
    // forces a full-grid repaint per drag event.
    assert!(super::should_send_winsize(true));
    assert!(!super::should_send_winsize(false));
}

#[test]
fn scroll_line_count_keeps_one_blank_below_a_content_cursor() {
    // Ctrl+U kills the wrapped tail: the cursor moves up onto content and the
    // cleared row below becomes a trailing blank. The scrollable count must
    // keep that one blank so the view doesn't scroll back a row as the line
    // clears.
    let (mut term, _tx) = super::bench_term();
    let p = &mut term.0.parser;
    let s = &mut term.0.state;
    p.advance(s, b"a\nb\nc\nd\ne");
    p.advance(s, b"\x1b[A\x1b[J");
    s.flush();
    assert_eq!(s.content_line_count(), 4, "rows 0..3 are content");
    assert_eq!(term.scroll_line_count(), 5, "keeps the cleared row below");
}
