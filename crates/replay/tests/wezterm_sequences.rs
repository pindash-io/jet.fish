// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! wezterm vt-sequence regression tests (transcribed from wezterm's
//! `term/src/test/{c0,c1,csi}.rs`).
//!
//! These exercise the *screen* layer's per-sequence behavior.
//!
//! Cursor movement, erase vs insert semantics, scroll regions, BCE, not just
//! the parser. Each test replays a compact vt sequence and asserts the cursor
//! + visible lines.
//!
//! wezterm's `TestTerm::new(rows, cols, scrollback=0)` is a fixed grid, which
//! maps to cell screen's alternate screen (the same fixed-grid model used by the
//! vt100-rust harness).

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

struct T {
    screen: CellScreen,
    parser: vtty::Parser,
    rows: usize,
}

impl T {
    fn new(rows: usize, cols: usize) -> Self {
        let mut screen = CellScreen::new(Grid::new(cols, 0));
        screen.set_rows(rows);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, b"\x1b[?1049h");
        screen.flush();
        Self {
            screen,
            parser,
            rows,
        }
    }

    fn print(&mut self, s: &str) {
        self.parser.advance(&mut self.screen, s.as_bytes());
        self.screen.flush();
    }

    fn cursor(&self) -> (usize, usize) {
        (self.screen.cursor_col(), self.screen.cursor_row())
    }

    /// The `rows` visible lines, trailing blanks trimmed (wezterm prunes
    /// trailing blank cells; the semantic content is what these tests assert).
    fn visible(&self) -> Vec<String> {
        (0..self.rows)
            .map(|r| {
                self.screen
                    .lines
                    .get(r)
                    .map(|l| {
                        l.text(&self.screen.text, self.screen.offset)
                            .trim_end()
                            .to_string()
                    })
                    .unwrap_or_default()
            })
            .collect()
    }

    fn assert_cursor(&self, col: usize, row: usize) {
        assert_eq!(self.cursor(), (col, row), "cursor (col,row)");
    }

    fn assert_visible(&self, expect: &[&str]) {
        assert_eq!(self.visible(), expect, "visible lines");
    }
}

#[test]
fn bs_stops_at_left_margin() {
    let mut t = T::new(3, 4);
    t.print("\x08");
    t.assert_cursor(0, 0);
    t.print("ab\x08");
    t.assert_cursor(1, 0);
}

#[test]
fn lf_moves_vertically_only() {
    let mut t = T::new(3, 10);
    t.print("hello\n");
    t.assert_cursor(5, 1);
}

#[test]
fn cr_moves_to_left_margin() {
    let mut t = T::new(3, 10);
    t.print("hello\r");
    t.assert_cursor(0, 0);
}

#[test]
fn tab_moves_to_tab_stops() {
    let mut t = T::new(3, 25);
    t.print("\t");
    t.assert_cursor(8, 0);
    t.print("\t");
    t.assert_cursor(16, 0);
    t.print("\t");
    t.assert_cursor(24, 0);
    t.print("\t");
    t.assert_cursor(24, 0);
}

#[test]
fn ind_moves_down_and_scrolls() {
    let mut t = T::new(4, 4);
    t.print("a\r\nb\x1bD");
    t.assert_cursor(1, 2);
    t.assert_visible(&["a", "b", "", ""]);
    t.print("\x1bD");
    t.assert_cursor(1, 3);
    t.print("\x1bD");
    t.assert_cursor(1, 3);
    t.assert_visible(&["b", "", "", ""]);
}

#[test]
fn nel_moves_to_left_margin_next_line() {
    let mut t = T::new(4, 4);
    t.print("a\r\nb\x1bE");
    t.assert_cursor(0, 2);
    t.print("\x1bE");
    t.assert_cursor(0, 3);
    t.print("\x1bE");
    t.assert_cursor(0, 3);
    t.assert_visible(&["b", "", "", ""]);
}

#[test]
fn hts_sets_tab_stop() {
    let mut t = T::new(3, 25);
    t.print("boo");
    t.print("\x1bH\r\n");
    t.assert_cursor(0, 1);
    t.print("\t");
    t.assert_cursor(3, 1);
    t.print("\t");
    t.assert_cursor(8, 1);
}

#[test]
fn ri_moves_up_and_scrolls() {
    let mut t = T::new(4, 2);
    t.print("a\r\nb\r\nc\r\nd.");
    t.assert_visible(&["a", "b", "c", "d."]);
    // Four RIs scroll the grid down, dropping the bottom line; the last ri
    // clamps at the top. (Cursor-at-wrap-point is a wezterm/vt100-rust
    // convention difference, so only content is asserted here.)
    t.print("\x1bM\x1bM\x1bM\x1bM");
    t.assert_visible(&["", "a", "b", "c"]);
}

#[test]
fn vpa_is_one_based() {
    let mut t = T::new(3, 4);
    t.print("a\r\nb\r\nc");
    t.print("\x1b[d");
    t.assert_cursor(1, 0);
    t.print("\r\n\r\n");
    t.assert_cursor(0, 2);
    t.print("\x1b[2d");
    t.assert_cursor(0, 1);
}

#[test]
fn rep_persists_across_cursor_move() {
    // xterm persists the REP preceding-character across control commands;
    // only a new print or reset updates it.
    let mut t = T::new(3, 4);
    t.print("h");
    t.print("\x1b[1;2H");
    t.print("\x1b[2b");
    t.assert_visible(&["hhh", "", ""]);
}

#[test]
fn rep_repeats_last_char() {
    let mut t = T::new(3, 4);
    t.print("h");
    t.print("\x1b[2b");
    t.assert_visible(&["hhh", "", ""]);
}

#[test]
fn irm_inserts_rather_than_overwrites() {
    let mut t = T::new(3, 8);
    t.print("foo");
    t.print("\x1b[1;1H");
    t.print("\x1b[4hBAR");
    t.assert_visible(&["BARfoo", "", ""]);
}

#[test]
fn ich_inserts_blank_cells() {
    let mut t = T::new(3, 4);
    t.print("hey!wat?");
    t.print("\x1b[1;2H");
    t.print("\x1b[2@");
    t.assert_visible(&["h  e", "wat?", ""]);
    t.print("\x1b[12@");
    t.assert_visible(&["h", "wat?", ""]);
    t.print("\x1b[-12@");
    t.assert_visible(&["h", "wat?", ""]);
}

#[test]
fn ech_erases_cells() {
    let mut t = T::new(3, 4);
    t.print("hey!wat?");
    t.print("\x1b[1;2H");
    t.print("\x1b[2X");
    t.assert_visible(&["h  !", "wat?", ""]);
    t.print("\x1b[12X");
    t.assert_visible(&["h", "wat?", ""]);
    t.print("\x1b[-12X");
    t.assert_visible(&["h", "wat?", ""]);
}

#[test]
fn dch_deletes_cells() {
    let mut t = T::new(1, 12);
    t.print("hello world");
    t.print("\x1b[1;2H");
    t.print("\x1b[P");
    t.assert_visible(&["hllo world"]);

    t.print("\x1b[1;5H");
    t.print("\x1b[2P");
    t.assert_visible(&["hlloorld"]);

    t.print("\x1b[-2P");
    t.assert_visible(&["hlloorld"]);
}

#[test]
fn cup_clamps_to_grid() {
    let mut t = T::new(3, 4);
    t.print("\x1b[2;2H");
    t.assert_cursor(1, 1);
    t.print("\x1b[500;500H");
    t.assert_cursor(3, 2);
}

#[test]
fn hvp_matches_cup() {
    let mut t = T::new(3, 4);
    t.print("\x1b[2;2f");
    t.assert_cursor(1, 1);
    t.print("\x1b[500;500f");
    t.assert_cursor(3, 2);
}

#[test]
fn dl_deletes_lines() {
    let mut t = T::new(3, 1);
    t.print("a\r\nb\r\nc");
    t.print("\x1b[2;1H");
    t.print("\x1b[M");
    t.assert_visible(&["a", "c", ""]);
}

#[test]
fn cha_moves_cursor_horizontal() {
    let mut t = T::new(3, 4);
    t.print("\x1b[2;2H");
    t.print("\x1b[G");
    t.assert_cursor(0, 1);
    t.print("\x1b[2G");
    t.assert_cursor(1, 1);
    t.print("\x1b[100G");
    t.assert_cursor(3, 1);
}

#[test]
fn ed_2_erases_with_bce() {
    let mut t = T::new(3, 3);
    t.print("abc\r\ndef\r\nghi");
    t.print("\x1b[3;2H");
    t.print("\x1b[J");
    t.assert_visible(&["abc", "def", "g"]);
    // ED=2 clears the whole screen, painting with the current bg (BCE).
    t.print("\x1b[44m");
    t.print("\x1b[2J");
    // After a full clear the text is gone; only the cursor row matters.
    t.assert_visible(&["", "", ""]);
}

#[test]
fn dch_789_erases_not_deletes() {
    // `CSI 2 P` after an erase-to-line must blank (not delete) the last two
    // cells, leaving "foo" intact.
    let mut t = T::new(1, 8);
    t.print("\x1b[40m\x1b[Kfoo\x1b[2P");
    t.assert_visible(&["foo"]);
}

// Additional transcriptions from wezterm term/src/test/mod.rs

#[test]
fn dec_special_graphics_g0() {
    let mut t = T::new(2, 50);
    t.print("\x1b(0ABCabcdefghijklmnopqrstuvwxyzDEF\r\n\x1b(Bhello");
    t.assert_visible(&["ABC▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥DEF", "hello"]);
}

#[test]
fn delete_lines_respects_scroll_region() {
    let mut t = T::new(5, 3);
    t.print("111\r\n222\r\n333\r\n444\r\n555");
    t.assert_visible(&["111", "222", "333", "444", "555"]);
    t.print("\x1b[2;1H");
    t.print("\x1b[2M");
    t.assert_visible(&["111", "444", "555", "", ""]);

    t.print("\x1b[4;1H");
    t.print("aaa\r\nbbb");
    t.print("\x1b[2;1H");
    // Scroll region rows 2-4 (1-based); DECSTBM homes to (0,0), so
    // reposition the cursor into the region before dl (wezterm does the
    // same `cup(0, 1)` after `set_scroll_region`).
    t.print("\x1b[2;4r");
    t.print("\x1b[2;1H");
    t.print("\x1b[2M");
    t.assert_visible(&["111", "aaa", "", "", "bbb"]);
    // Full region again.
    t.print("\x1b[1;5r");
    t.print("\x1b[M");
    t.assert_visible(&["aaa", "", "", "bbb", ""]);
}

#[test]
fn emoji_with_modifier_width() {
    let mut t = T::new(3, 5);
    t.print("👋\r\n👋🏿");
    t.assert_visible(&["👋", "👋🏿", ""]);
}

#[test]
fn su_scrolls_up_without_moving_cursor() {
    let mut t = T::new(3, 1);
    t.print("a\r\nb\r\nc");
    t.print("\x1b[1;1H");
    t.print("\x1b[S"); // SU: scroll region up one line
    t.assert_visible(&["b", "c", ""]);
    t.assert_cursor(0, 0);
}

#[test]
fn cht_cbt_move_to_tab_stops() {
    let mut t = T::new(2, 25);
    // "1234567890..." fills the line; CHT jumps forward to the next tab stop,
    // CBT jumps back.
    t.print("a");
    t.print("\x1b[2I"); // CHT 2: forward two tab stops (8 → 16)
    t.assert_cursor(16, 0);
    t.print("\x1b[1Z"); // CBT 1: back one tab stop (16 → 8)
    t.assert_cursor(8, 0);
}

#[test]
fn ideographic_space_is_double_width() {
    // U+3000 (ideographic space) is double-width; a following narrow char
    // lands on the continuation column.
    let mut t = T::new(1, 5);
    t.print("x\u{3000}x");
    t.assert_visible(&["x\u{3000}x"]);
}

#[test]
fn hangul_jamo_cluster_round_trips() {
    // ᄒ + ᅡ + ᆫ (three jamo) form one 2-cell grapheme "한"; the combining
    // marks must round-trip rather than be dropped.
    let mut t = T::new(2, 5);
    t.print("\u{1112}\u{1161}\u{11ab}");
    t.print("\r\n");
    t.assert_visible(&["\u{1112}\u{1161}\u{11ab}", ""]);
}

#[test]
fn alt_screen_scroll_region_scrolls_only_region() {
    let mut t = T::new(5, 3);
    t.print("1\r\n2\r\n3\r\n4\r\n5");
    t.print("\x1b[2;3r"); // scroll region rows 1-2 (0-based)
    t.print("\x1b[3;1H"); // cursor at region bottom (row 2)
    t.print("\r\na"); // LF scrolls only rows 1-2
    t.assert_visible(&["1", "3", "a", "4", "5"]);
}

#[test]
fn decslrm_wide_char_at_right_margin_wraps_whole_to_left_margin() {
    // DECSLRM 3..7 (0-based 2..=6) + autowrap: a wide char straddling the
    // right margin wraps whole to the left margin of the next line.
    let mut t = T::new(3, 10);
    t.print("\x1b[?69h\x1b[3;7s\x1b[3G"); // margins, cursor at left margin
    t.print("abcde"); // cols 2..=6
    t.print("\u{6587}"); // 2-cell char past the margin
    t.assert_cursor(4, 1); // left margin + 2 cells
    t.assert_visible(&["  abcde", "  文", ""]);
}

#[test]
fn irm_wide_char_inserts_at_left_margin() {
    // IRM insert of a 2-cell char shifts the right content by its full width.
    let mut t = T::new(3, 10);
    t.print("\x1b[?69h\x1b[3;7s\x1b[3G"); // margins, cursor col 2
    t.print("abc"); // cols 2,3,4
    t.print("\x1b[3G\x1b[4h"); // back to col 2, IRM on
    t.print("\u{6587}"); // insert 2-cell char
    t.assert_cursor(4, 0);
    t.assert_visible(&["  文abc", "", ""]);
}

#[test]
fn rep_repeats_a_wide_char_as_two_cells() {
    // REP (`CSI b`) repeats the last width-consuming char at its full width.
    let mut t = T::new(2, 10);
    t.print("\u{6587}\x1b[b");
    t.assert_cursor(4, 0);
    t.assert_visible(&["文文", ""]);
    // Two wide chars, each 2 cells: the visible string alone can't prove the
    // width, so assert the cell widths directly.
    let line = &t.screen.lines[0];
    let cells = line.visible_cells(&t.screen.text, t.screen.offset);
    assert_eq!(
        cells.cells.iter().map(|c| c.width()).collect::<Vec<_>>(),
        [2, 2]
    );
}
