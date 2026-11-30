// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Selection bounds: semantic line and word extents, and the rectangle shape.

use vtty::Parser;

use super::*;

#[test]
fn semantic_line_bounds_include_wrapped_continuations() {
    // Triple-click line selection spans the whole soft-wrapped logical line.
    let mut screen = screen(5, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"12345abc\r\nZ"); // row 0 wraps into row 1
    screen.flush();
    assert_eq!(screen.semantic_line_bounds(0), (0, 2));
    assert_eq!(screen.semantic_line_bounds(1), (0, 2));
    assert_eq!(
        screen.semantic_line_bounds(2),
        (2, 3),
        "explicit row is its own line"
    );
}

#[test]
fn semantic_word_bounds_are_inclusive() {
    // Double-click word selection returns the inclusive last cell (matching
    // the click handler's `active = right`): it must not include the
    // trailing space/escape char.
    let mut screen = screen(20, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"hello world");
    screen.flush();
    assert_eq!(
        screen.semantic_word_bounds(0, 0),
        (0, 4),
        "\"hello\" is cols 0..=4, not 0..=5 (trailing space)"
    );
    assert_eq!(
        screen.semantic_word_bounds(6, 0),
        (6, 10),
        "\"world\" is cols 6..=10"
    );
}

#[test]
fn rectangle_selection_extracts_column_wise() {
    // Alt+drag rectangle copy: each row contributes only its columns
    // [left..=right].
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"abcdef\r\nghijkl\r\nmnopqr");
    screen.flush();
    // Rectangle cols 1..=3 across rows 0..=2.
    assert_eq!(
        screen.selection_text_rectangle(
            CellPoint { col: 1, line: 0 },
            CellPoint { col: 3, line: 2 }
        ),
        "bcd\nhij\nnop"
    );
}
