// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Scrollback: the in-memory ring, the trim path, and index shifting.

use vtty::Parser;

use super::*;

#[test]
fn trim_scrollback_drops_oldest_and_shifts_indices() {
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"0\r\n1\r\n2\r\n3\r\n4\r\n5");
    screen.flush();
    assert_eq!(screen.line_count(), 6);
    assert_eq!(screen.cursor_row(), 5);
    let trimmed = screen.trim_scrollback(2);
    assert_eq!(trimmed, "0");
    assert_eq!(screen.line_count(), 5);
    assert_eq!(screen.line_text(0), "1");
    assert_eq!(screen.line_text(4), "5");
    assert_eq!(screen.cursor_row(), 4);
}

#[test]
fn trim_scrollback_preserves_blank_lines_byte_for_byte() {
    // A blank clustered line contributes an empty segment, so the archived
    // text keeps the separating newline rather than collapsing it.
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"abc\r\n\r\ntail\r\nmore\r\nend\r\nzzz");
    screen.flush();
    // keep = rows, 3 + max_lines, 1 = 4; drop = 6 - 4 = 2, "abc", "".
    assert_eq!(screen.trim_scrollback(1), "abc\n");
}

#[test]
fn trim_scrollback_preserves_leading_gap_spaces() {
    // A raw-lf column pad, cursor positioned past the content archives its
    // leading gap as literal spaces.
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[3Gx\r\nabc\r\ntail\r\nend");
    screen.flush();
    assert_eq!(screen.trim_scrollback(0), "  x");
}

#[test]
fn trim_scrollback_preserves_materialized_line_text() {
    // A mid-line overwrite coerces Clustered: Cells; the archived text is
    // the materialized view, a blank continuation stays a space.
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"abcdef\rX\r\ntail\r\nmore\r\nend");
    screen.flush();
    assert_eq!(screen.trim_scrollback(0), "Xbcdef");
}

#[test]
fn trim_after_full_clear_reanchors_multibyte_ranges() {
    // A full-screen clear (ED2) blanks every line but leaves the old arena
    // bytes dead. The first trim must rebuild the arena before re-anchoring,
    // or the shifted ranges land mid-char and the next read panics.
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    for i in 0..10 {
        parser.advance(&mut screen, format!("row {i} —\r\n").as_bytes());
    }
    screen.flush();
    parser.advance(&mut screen, b"\x1b[2J\x1b[H");
    screen.flush();
    for i in 0..10 {
        parser.advance(&mut screen, format!("next {i} —\r\n").as_bytes());
    }
    screen.flush();
    assert!(!screen.trim_scrollback(2).is_empty());
    // Each surviving line must still resolve, a mid-char range panics here.
    for i in 0..screen.line_count() {
        let _ = screen.line_text(i);
    }
}

#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
#[test]
fn image_anchor_shifts_on_scrollback_trim() {
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    // Fill past the keep threshold, rows + scrollback_limit.
    s.reserve_lines(8);
    for _ in 0..40 {
        p.advance(&mut s, b"0123456789abcdef\n");
    }
    // Place a sixel at the current cursor, row 39.
    p.advance(&mut s, b"\x1bPq#0;2;100;0;0~\x1b\\");
    let before = s.image().expect("sixel not decoded").anchor.y;
    // Trim to the scrollback limit.
    let drop = s.lines.len() - (24 + 8);
    s.trim_impl(8, true, false, 0, |_| {});
    let after = s.image().expect("image survives trim").anchor.y;
    assert_eq!(before.saturating_sub(drop), after, "image anchor shifts with the trim");
}

/// Out-of-order appends, TUI redraws re-append a row's text to the arena
/// tail, leaving the old copy dead. `compact_text_arena` reclaims it.
#[test]
fn compact_text_arena_reclaims_out_of_order_dead_bytes() {
    let mut s = screen(80, 24);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b[?1049h");
    p.advance(&mut s, b"abc\r\ndef");
    s.flush();
    let before = s.text.len();

    // Alternate appends between the two rows, tracking each row's 1-based end
    // column so every write lands exactly at the end, an out-of-order append, not
    // a mid-line overwrite.
    let mut end_cols = [4_usize, 4_usize];
    for i in 0..200 {
        let r = i % 2;
        let col = end_cols[r];
        p.advance(&mut s, format!("\x1b[{};{}Hx", r + 1, col).as_bytes());
        s.flush();
        end_cols[r] += 1;
    }
    let grown = s.text.len();
    assert!(grown > before, "out-of-order appends must grow the arena: {before} -> {grown}");

    let row0_before = s.lines[0].text(&s.text, s.offset);
    let row1_before = s.lines[1].text(&s.text, s.offset);
    s.compact_text_arena();
    assert!(
        s.text.capacity() < grown,
        "compaction must reclaim dead bytes: cap {} vs grown {grown}",
        s.text.capacity()
    );
    assert_eq!(
        s.lines[0].text(&s.text, s.offset),
        row0_before,
        "row 0 text must survive compaction"
    );
    assert_eq!(
        s.lines[1].text(&s.text, s.offset),
        row1_before,
        "row 1 text must survive compaction"
    );
}
