// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Erase operations: ED/EL/DECSED, clustered fills, and reflow interplay.

use vtty::Parser;

use super::*;

#[test]
fn ed0_erase_below_keeps_viewport_height() {
    // ED-0 (CSI J) must blank the lines below the cursor, not truncate the
    // buffer: a terminal's viewport is a fixed `rows` grid. Truncation made
    // the grid height oscillate between a short prompt and the full viewport
    // (the "unstable grid").
    let mut s = screen(10, 5);
    send_all(&mut s, &[b"ab\r\ncd", b"\x1b[J"]);
    assert_eq!(s.lines.len(), 5, "viewport must stay `rows` tall");
    assert_eq!(s.line_text(0), "ab");
    // ED0 erases the cursor line from the cursor to the full line width, so
    // `cd` gains materialized trailing erase blanks.
    assert_eq!(s.line_text(1).trim_end(), "cd");
}

#[test]
fn erase_fill_stays_clustered() {
    // ED=2 (clear) fills the viewport with blank lines carrying the SGR bg.
    // They must stay in the compact Clustered shape (one blank cluster), not
    // materialize into `grid.x` cells: the latter is 15× the memory once
    // those blank rows scroll into the scrollback.
    let mut s = screen(10, 5);
    // Red background, then clear the screen.
    send(&mut s, b"\x1b[41m\x1b[2J");
    assert_eq!(s.line_shapes(), (5, 0), "blank lines must stay clustered");
    // The clear fill carries the red background (not the default).
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.len(), 10, "a blank line materializes `cols` cells");
    let bg = s.resolve_bg(&cells[0].attrs(&s.styles), 0, 0);
    assert_ne!(bg, 0, "clear fill must carry the SGR bg");
}

#[test]
fn scrolled_edited_line_reclusters_into_scrollback() {
    // An edited (random-access) line materializes as a cell grid (~15× the
    // clustered shape). Once it scrolls out of the viewport into the
    // scrollback it must compact back to the clustered shape: history is
    // read-only, so the per-cell `protected` bit is safe to drop.
    let mut s = screen(10, 3);
    let mut parser = Parser::new();
    parser.advance(&mut s, b"abcdef");
    // Overwrite mid-line (cup 1;3): coerce line 0 to the cell grid.
    send(&mut s, b"\x1b[1;3HX");
    assert_eq!(s.line_shapes().1, 1, "mid-line edit must coerce one line");
    // lf at the bottom scrolls line 0 into the scrollback (and re-clusters).
    send(&mut s, b"\x1b[3;1H\r\n");
    let vp_start = s.lines.len().saturating_sub(3);
    assert!(vp_start >= 1, "line 0 must have left the viewport");
    assert_eq!(s.line_text(0), "abXdef", "re-cluster keeps the content");
    assert_eq!(s.line_shapes().1, 0, "the scroll must re-cluster the line");
}

#[test]
fn erase_line_and_dsr_reply() {
    let s = parse(b"hello\r\x1b[K\x1b[6n", 80);
    // EL blanks the full line width with the current bg (spaces), not
    // truncation and not just the materialized content.
    assert_eq!(s.line_text(0).trim_end(), "");
    assert_eq!(s.lines[0].len(), 0);
    let reply = s.shared.pending_reply.clone().unwrap();
    assert_eq!(reply, b"\x1b[1;1R");
}

#[test]
fn insert_and_delete_chars() {
    let s = parse(b"abcd\x1b[2D\x1b[2@XX\x1b[2P", 80);
    // "abcd" → cursor left 2 → insert 2 blanks → overwrite with "xx"
    // → delete 2 chars at the cursor ("cd"). The line is padded back to
    // the grid width by DCH (vt100-rust `row.resize`), so trim the tail.
    assert_eq!(s.line_text(0).trim_end(), "abXX");
}

#[test]
fn insert_delete_lines_keep_fixed_grid() {
    let mut screen = screen(80, 3);
    let mut parser = Parser::new();
    // Alt screen: write a/b/c, insert 1 line at row 1 (il), then delete
    // 1 line at row 1 (dl). The grid must stay 3 rows.
    parser.advance(
        &mut screen,
        b"\x1b[?1049h\x1b[1;3r\x1b[1;1Ha\r\nb\r\nc\x1b[1;1H\x1b[L",
    );
    screen.flush();
    assert_eq!(screen.line_count(), 3);
    assert_eq!(screen.line_text(0), "");
    assert_eq!(screen.line_text(1), "a");
    assert_eq!(screen.line_text(2), "b");
}

#[test]
fn insert_delete_lines_multi_count() {
    let mut screen = screen(80, 4);
    let mut parser = Parser::new();
    parser.advance(
        &mut screen,
        b"\x1b[?1049h\x1b[1;4r\x1b[1;1Ha\r\nb\r\nc\r\nd\x1b[2;1H\x1b[2L",
    );
    screen.flush();
    assert_eq!(screen.line_count(), 4);
    assert_eq!(screen.line_text(0), "a");
    assert_eq!(screen.line_text(1), "");
    assert_eq!(screen.line_text(2), "");
    assert_eq!(screen.line_text(3), "b");
}

#[test]
fn delete_lines_multi_count() {
    let mut screen = screen(80, 4);
    let mut parser = Parser::new();
    parser.advance(
        &mut screen,
        b"\x1b[?1049h\x1b[1;4r\x1b[1;1Ha\r\nb\r\nc\r\nd\x1b[2;1H\x1b[2M",
    );
    screen.flush();
    assert_eq!(screen.line_count(), 4);
    assert_eq!(screen.line_text(0), "a");
    assert_eq!(screen.line_text(1), "d");
    assert_eq!(screen.line_text(2), "");
    assert_eq!(screen.line_text(3), "");
}

#[test]
fn decfra_fill_rect_and_decera_erase_rect() {
    // DECFRA (`CSI Pch;Pt;Pl;Pb;Pr $ x`) fills a rectangle; DECERA
    // (`CSI Pt;Pl;Pb;Pr $ z`) erases it (spaces).
    let s = parse(b"\x1b[2;2;2;3$z\x1b[88;1;1;3;4$x", 10);
    // Row 0 cols 0..2 = 'X', row 1 col 0..3 = 'X', row 2 cols 0..3 = 'X',
    // and the erased row 1 cols 1..2 are spaces.
    assert!(s.line_text(0).starts_with("XXX"));
    assert!(s.line_text(2).starts_with("XXXX"));
}

#[test]
fn deccara_and_decrara_change_and_reverse_attrs() {
    let mut screen = screen(10, 1);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049hAB");
    screen.flush();
    // DECCARA 1 (bold) on row 1, col 1 → 'A' becomes bold.
    parser.advance(&mut screen, b"\x1b[1;1;1;1;1$r");
    screen.flush();
    let cells = screen.visible_cells_at(0);
    assert!(
        cells[0].attrs(&screen.styles).bold(),
        "DECCARA must set bold"
    );
    assert!(
        !cells[1].attrs(&screen.styles).bold(),
        "DECCARA must not touch other cells"
    );
    // DECRARA 1 (bold) toggles it back off.
    parser.advance(&mut screen, b"\x1b[1;1;1;1;1$t");
    screen.flush();
    let cells = screen.visible_cells_at(0);
    assert!(
        !cells[0].attrs(&screen.styles).bold(),
        "DECRARA must toggle bold off"
    );
}

#[test]
fn rect_commands_clamp_to_grid() {
    let mut screen = screen(10, 3);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[?1049h");
    screen.flush();
    // DECFRA with bottom = 999999999 fills rows 0..2 (clamped), not a
    // billion blank lines.
    parser.advance(&mut screen, b"\x1b[65;1;1;999999999;2$x");
    screen.flush();
    assert_eq!(screen.lines.len(), 3, "grid must stay fixed");
    assert!(screen.line_text(0).starts_with("AA"));
    assert!(screen.line_text(2).starts_with("AA"));
    // DECCARA with the same huge bottom must also clamp (no pad).
    parser.advance(&mut screen, b"\x1b[1;1;1;999999999;1;1$r");
    screen.flush();
    assert_eq!(screen.lines.len(), 3);
}

#[test]
fn decrcra_checksums_rectangular_area() {
    let mut screen = screen(80, 2);
    let mut parser = Parser::new();
    // Alt screen: "ab" on row 0, "cd" on row 1.
    parser.advance(&mut screen, b"\x1b[?1049hAB\r\nCD");
    screen.flush();
    // DECRQCRA id=1 over rows 1-2, cols 1-2: 'A'+'B'+'C'+'D' = 0x10A.
    parser.advance(&mut screen, b"\x1b[1;1;1;1;2;2*y");
    screen.flush();
    assert_eq!(
        screen.shared.pending_reply.as_deref(),
        Some(&b"\x1bP1!~010A\x1b\\"[..])
    );
    // A cell past the screen's content counts as a space (0x20).
    screen.take_pending_reply();
    parser.advance(&mut screen, b"\x1b[2;1;3;3;3;3*y");
    screen.flush();
    assert_eq!(
        screen.shared.pending_reply.as_deref(),
        Some(&b"\x1bP2!~0020\x1b\\"[..])
    );
}

#[test]
fn erase_above_blanks_from_top_to_cursor() {
    let s = parse(b"aaa\r\nbbb\r\nccc\x1b[2;3H\x1b[1J", 80);
    // Cursor row 1 (0-based), col 2. ED=1 blanks line 0 entirely and
    // line 1 columns 0..=2.
    assert_eq!(s.line_text(0).trim_end(), "");
    assert_eq!(s.line_text(1), "   ");
    assert_eq!(s.line_text(2), "ccc");
}

#[test]
fn ed1_preserves_scrollback() {
    // ED=1 erases only the viewport rows above the cursor.
    // `clearRows 0..cursor.y-1`), not the scrollback above the viewport.
    let mut s = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut s, b"a\r\nb\r\nc\r\nd\r\ne"); // scrollback 2 + viewport 3
    s.flush();
    // Cursor to viewport row 2 (absolute line 3 = "d"), then ED=1.
    send(&mut s, b"\x1b[2;1H\x1b[1J");
    assert_eq!(s.line_text(0), "a", "scrollback kept");
    assert_eq!(s.line_text(1), "b", "scrollback kept");
    assert_eq!(
        s.line_text(2).trim(),
        "",
        "viewport row above cursor cleared"
    );
    assert_eq!(s.line_text(3).trim(), "", "cursor line cleared to cursor");
    assert_eq!(s.line_text(4), "e", "row below cursor untouched");
}

#[test]
fn ed2_preserves_scrollback_clears_viewport() {
    // ED=2 clears the viewport only, preserving the scrollback above it
    // (ED=3 is what drops history).
    let mut s = screen(10, 3);
    let mut p = Parser::new();
    // Fill 5 lines → scrollback 2 + viewport 3.
    send(&mut s, b"a\r\nb\r\nc\r\nd\r\ne");
    assert_eq!(s.lines.len(), 5);
    p.advance(&mut s, b"\x1b[2J"); // ED=2
    s.flush();
    assert_eq!(s.lines.len(), 5, "scrollback + viewport rows preserved");
    assert_eq!(s.line_text(0), "a", "scrollback line 0 kept");
    assert_eq!(s.line_text(1), "b", "scrollback line 1 kept");
    assert_eq!(s.line_text(2).trim(), "", "viewport line 2 cleared");
    assert_eq!(s.line_text(3).trim(), "", "viewport line 3 cleared");
    assert_eq!(s.line_text(4).trim(), "", "viewport line 4 cleared");
}

#[test]
fn erase_scrollback_drops_lines_above_cursor() {
    let s = parse(b"aaa\r\nbbb\r\nccc\x1b[3;1H\x1b[3J", 80);
    assert_eq!(s.line_count(), 1);
    assert_eq!(s.line_text(0), "ccc");
}

#[test]
fn csi22j_erases_scrollback_and_screen() {
    let mut s = CellScreen::new(Grid::new(4, 2));
    send(&mut s, b"aaa\r\nbbb\r\nccc\r\nddd");
    assert_eq!(s.line_count(), 4);
    // Kitty CSI 22 J: erase the scrollback and clear the screen.
    send(&mut s, b"\x1b[22J");
    assert_eq!(s.line_count(), 2);
    // Both viewport rows are blank (4 blank cells each).
    assert_eq!(s.line_text(0), "    ");
    assert_eq!(s.line_text(1), "    ");
}

#[test]
fn erase_scrollback_shifts_osc133_markers() {
    // ED-3 erases the scrollback and must shift the prompt/output/input rows
    // like trim_scrollback (or drop them when they were erased).
    let mut screen = screen(20, 2);
    let mut p = Parser::new();
    // 4 rows of content; A/B/C markers land at rows 1,2,3.
    p.advance(&mut screen, b"\x1b]133;A\x1b\\$ \r\n");
    p.advance(&mut screen, b"\x1b]133;B\x1b\\echo\r\n");
    p.advance(&mut screen, b"\x1b]133;C\x1b\\hi\r\n");
    p.advance(&mut screen, b"\x1b]133;A\x1b\\$ ");
    screen.flush();
    assert_eq!(screen.input_start_row(), Some(1));
    assert_eq!(screen.output_start_row(), Some(2));
    assert_eq!(screen.prompt_start_row(), Some(3));
    // ED-3 clears the 2 scrollback rows; the surviving markers shift down.
    p.advance(&mut screen, b"\x1b[3J");
    screen.flush();
    assert_eq!(screen.input_start_row(), None, "input row erased");
    assert_eq!(screen.output_start_row(), Some(0), "output row shifted");
    assert_eq!(screen.prompt_start_row(), Some(1), "prompt row shifted");
}

#[test]
fn decsca_protects_cells_from_selective_erase() {
    // DECSCA 1 marks printed cells protected; DECSEL (`CSI ? K`) skips them,
    // while a normal EL (`CSI K`) erases everything.
    let mut screen = screen(20, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[1\"qPROTECT"); // protected "PROTECT"
    p.advance(&mut screen, b"\x1b[0\"qnormal"); // unprotected "normal"
    screen.flush();
    assert_eq!(screen.line_text(0), "PROTECTnormal");
    // Selective erase (DECSEL EL-2) removes only the unprotected tail.
    p.advance(&mut screen, b"\x1b[?2K");
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "PROTECT");
    // A normal EL-2 clears everything (protection is ignored).
    p.advance(&mut screen, b"\x1b[2K");
    screen.flush();
    assert!(screen.line_text(0).trim().is_empty());
}

#[test]
fn insert_lines_noops_outside_horizontal_margins() {
    // il is a no-op when the cursor is outside the DECSLRM left/right margins
    // (il checks x too, not just the row).
    let mut screen = screen(20, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"row1\r\nrow2\r\nrow3\r\nrow4");
    p.advance(&mut screen, b"\x1b[?69h\x1b[5;15s"); // DECSLRM 5..15, homes to col 0
    screen.flush();
    assert_eq!(screen.cursor_col(), 0, "cursor homed to col 0");
    let before = screen.lines.len();
    // Move outside the margins (col 0), then il.
    p.advance(&mut screen, b"\x1b[1G\x1b[L"); // CHA col 0, then IL
    screen.flush();
    assert_eq!(screen.lines.len(), before, "IL outside margins is a no-op");
    // Inside the margins (col 5), il acts.
    p.advance(&mut screen, b"\x1b[6G\x1b[L");
    screen.flush();
    assert_eq!(screen.cursor_col(), 4, "cursor returns to the left margin");
}

#[test]
fn insert_lines_respects_decsldrm_margins() {
    // il inside a DECSLRM horizontal margin must shift only the margin
    // columns; cells outside the margin (a vertical split's other pane)
    // stay put. nvim scrolls the left tree with `CSI 1;40s` + `CSI M`/`L`.
    let mut screen = screen(6, 4);
    let mut p = Parser::new();
    p.advance(
        &mut screen,
        b"\x1b[?1049h\x1b[1;4r\x1b[1;1HL1XR1\r\nL2XR2\r\nL3XR3\r\nL4XR4",
    );
    screen.flush();
    // DECSLRM 1..2 (the left pane), then il at row 2 inside the margin.
    p.advance(&mut screen, b"\x1b[?69h\x1b[1;2s\x1b[2;1H\x1b[L");
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "L1XR1");
    assert_eq!(screen.line_text(1).trim_end(), "  XR2"); // blank left pane, editor preserved
    assert_eq!(screen.line_text(2).trim_end(), "L2XR3"); // old row1 left pane shifted down
    assert_eq!(screen.line_text(3).trim_end(), "L3XR4");
    assert_eq!(screen.cursor_col(), 0, "cursor returns to the left margin");
}

#[test]
fn delete_lines_respects_decsldrm_margins() {
    // dl inside a DECSLRM horizontal margin shifts only the margin columns
    // up; the editor columns outside the margin stay put.
    let mut screen = screen(6, 4);
    let mut p = Parser::new();
    p.advance(
        &mut screen,
        b"\x1b[?1049h\x1b[1;4r\x1b[1;1HL1XR1\r\nL2XR2\r\nL3XR3\r\nL4XR4",
    );
    screen.flush();
    p.advance(&mut screen, b"\x1b[?69h\x1b[1;2s\x1b[2;1H\x1b[M");
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "L1XR1");
    assert_eq!(screen.line_text(1).trim_end(), "L3XR2"); // old row2 left pane shifted up
    assert_eq!(screen.line_text(2).trim_end(), "L4XR3");
    assert_eq!(screen.line_text(3).trim_end(), "  XR4"); // blank left pane at the bottom
    assert_eq!(screen.cursor_col(), 0, "cursor returns to the left margin");
}

#[test]
fn ech_resets_wrap_and_decesech_skips_protected() {
    // ECH resets the row's soft-wrap flag; DECSECH (`CSI ? X`) skips DECSCA
    // protected cells.
    let mut screen = screen(6, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[1\"qABC"); // DECSCA 1, "ABC" protected
    p.advance(&mut screen, b"\x1b[0\"qD"); // DECSCA 0, "D" unprotected
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "ABCD");
    // DECSECH 2 erases only the unprotected "D" (and the cursor's cell).
    p.advance(&mut screen, b"\x1b[1;4H\x1b[?2X");
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "ABC");
    // A normal ECH clears everything regardless of protection.
    p.advance(&mut screen, b"\x1b[1;1H\x1b[2X");
    screen.flush();
    assert_eq!(screen.line_text(0).trim(), "C");
}

#[test]
fn ich_dch_clamp_to_decsldrm_right_margin() {
    // ICH/DCH clamp to the remaining cells within the DECSLRM right margin
    // (insert/delete blank cells).
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s\x1b[4G"); // DECSLRM 4..8, CHA to left margin
    p.advance(&mut screen, b"abcde"); // cols 4..8 (5 chars)
    p.advance(&mut screen, b"\x1b[5G\x1b[999@"); // CHA col 5, ICH huge
    screen.flush();
    // ICH clamps to (right - x + 1) = 4 and shifts within the margin region:
    // 'b'..'e' are dropped, cells after the right margin are preserved.
    assert_eq!(screen.line_text(0).trim(), "a");
}

#[test]
fn ich_dch_noop_outside_horizontal_margins() {
    // ICH/DCH do nothing when the cursor is outside the DECSLRM margins
    // (insert/delete return early).
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?69h\x1b[4;8s"); // DECSLRM 4..8 (0-based 3..7)
    p.advance(&mut screen, b"abc"); // cols 0..2, left of the margin
    // Cursor at col 1 (left of the margin), ICH huge → no-op.
    p.advance(&mut screen, b"\x1b[2G\x1b[999@");
    screen.flush();
    assert_eq!(
        screen.line_text(0).trim_end(),
        "abc",
        "ICH outside the margins is a no-op"
    );
    // Cursor at col 9 (right of the margin), DCH huge → no-op.
    p.advance(&mut screen, b"\x1b[10G\x1b[999P");
    screen.flush();
    assert_eq!(
        screen.line_text(0).trim_end(),
        "abc",
        "DCH outside the margins is a no-op"
    );
}

#[test]
fn decesed_below_skips_protected_cells() {
    // DECSED-0 (selective erase below) skips DECSCA-protected cells in the
    // lines below the cursor, not just the current line.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[1\"qXXX"); // protected "XXX" on row 0
    p.advance(&mut screen, b"\r\n\x1b[0\"qYYY\r\n"); // unprotected "YYY" on row 1
    p.advance(&mut screen, b"\x1b[1;1H\x1b[?0J"); // DECSED-0 from row 0
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "XXX", "protected row kept");
    assert_eq!(
        screen.line_text(1).trim_end(),
        "",
        "unprotected row cleared"
    );
}

#[test]
fn ed0_at_column_zero_keeps_the_row_full_width() {
    // `CSI 0 J` at column 0 erases the cursor row whole. The trimmed row must
    // stay the canonical full-width blank: restoring only its cell count left a
    // row that reported a width but materialized no cells, which the replay
    // snapshots caught as an empty row between two blank ones.
    let mut screen = screen(10, 3);
    let mut p = Parser::new();
    p.advance(&mut screen, b"hello\r\nworld");
    p.advance(&mut screen, b"\x1b[1;1H\x1b[0J");
    screen.flush();
    for row in 0..3 {
        let line = &screen.lines[row];
        assert_eq!(
            line.visible_cells(&screen.text, screen.offset).len(),
            line.len(),
            "row {row} must materialize every cell it counts"
        );
        assert_eq!(screen.line_text(row), " ".repeat(10), "row {row} blank");
    }
}
