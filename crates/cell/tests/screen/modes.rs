// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Modes and charsets: SO/SI, DEC private modes, DECSCUSR.

use jetfish_globals::Phase;
use vtty::{CursorStyle, MouseButton, Parser};

use super::*;

#[test]
fn so_si_shifts_active_charset() {
    // `ESC ) 0` designates G1 to DEC Special Graphics; so (`0x0e`)
    // shifts into G1 so `q` maps to `─`; si (`0x0f`) shifts back to G0.
    let s = parse(b"\x1b)0\x0eqq\x0fq", 80);
    assert_eq!(s.line_text(0), "──q");
}

#[test]
fn dcs_legacy_sync_updates_set_mode() {
    // `DCS = 1 s ST` / `DCS = 2 s ST`: legacy iTerm2 BSU/ESU.
    let s = parse(b"\x1bP=1s\x1b\\", 80);
    assert!(s.synchronized_output_active());
    let s = parse(b"\x1bP=2s\x1b\\", 80);
    assert!(!s.synchronized_output_active());
}

#[test]
fn decscusr_sets_cursor_shape() {
    let s = parse(b"\x1b[6 q", 80);
    assert_eq!(s.cursor_shape(), CursorStyle::Bar);
    let s = parse(b"\x1b[2 q", 80);
    assert_eq!(s.cursor_shape(), CursorStyle::Block);
    let s = parse(b"\x1b[4 q", 80);
    assert_eq!(s.cursor_shape(), CursorStyle::Underline);
}

#[test]
fn charset_line_drawing_maps_ascii_to_box_drawing() {
    // `ESC ( 0` designates DEC Special Graphics: 'q'→─, 'x'→│, 'l'→┌.
    let s = parse(b"\x1b(0lqk\x1b(B q", 80);
    assert_eq!(s.line_text(0), "┌─┐ q");
}

#[test]
fn dec_special_graphics_full_table() {
    let s = parse(b"\x1b(0_`abcdefghijklmnopqrstuvwxyz{|}~\x1b(B", 80);
    assert_eq!(s.line_text(0), " ◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£·");
}

#[test]
fn ris_resets_everything() {
    let s = parse(b"\x1b[31mhello\x1b(0\x1bcX", 80);
    // `ESC c` (RIS) clears the screen and resets pen/charset, so X is
    // plain default-coloured ASCII, not red or line-drawing.
    assert_eq!(s.line_text(0), "X");
}

#[test]
fn ris_on_main_resets_to_full_grid() {
    // RIS on the MAIN screen must reset to `rows` empty lines (the set_rows
    // postcondition), not one line + a single-row scroll region: the old
    // code left the screen stuck at one line, so linefeed/scrolling broke.
    let mut screen = screen(80, 24);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"hello\r\nworld");
    parser.advance(&mut screen, b"\x1bc");
    screen.flush();
    assert_eq!(screen.lines.len(), 24);
    for _ in 0..25 {
        parser.advance(&mut screen, b"x\r\n");
    }
    screen.flush();
    assert!(screen.lines.len() >= 25, "scrollback should grow after RIS");
}

#[test]
fn decstr_and_ris_reset_keyboard_flags() {
    // A program that sets kitty disambiguate and crashes must not leave the
    // Ctrl+C stuck as a CSI-u in the shell. DECSTR (CSI !p) and RIS (ESC c)
    // both reset the flags + the stack.
    let mut screen = screen(10, 5);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[>5u"); // push flags = 5
    assert_eq!(screen.keyboard_flags(), 5);
    parser.advance(&mut screen, b"\x1b[!p"); // DECSTR
    assert_eq!(screen.keyboard_flags(), 0, "DECSTR resets kitty flags");

    parser.advance(&mut screen, b"\x1b[>5u"); // push again
    assert_eq!(screen.keyboard_flags(), 5);
    parser.advance(&mut screen, b"\x1bc"); // RIS
    assert_eq!(screen.keyboard_flags(), 0, "RIS resets kitty flags");
}

#[test]
fn decstr_soft_reset_keeps_content() {
    let s = parse(b"hello\x1b[31m\x1b[!pX", 80);
    // DECSTR resets the pen (X is not red) but keeps the screen content
    // and the cursor position (X appends, not overwrites 'h').
    assert_eq!(s.line_text(0), "helloX");
}

#[test]
fn ansi_save_restore_cursor() {
    let s = parse(b"abc\x1b[s\x1b[1;1HZ\x1b[uY", 80);
    // Save at col 3; move home, write Z (overwrites 'a'); restore col 3,
    // write Y (appends at end) → "ZbcY".
    assert_eq!(s.line_text(0), "ZbcY");
}

#[test]
fn decsc_decrc_restores_charset() {
    let s = parse(b"\x1b(0\x1b7\x1b(B\x1b8q", 80);
    assert_eq!(s.line_text(0), "─");
}

#[test]
fn decom_origin_mode_positions_relative_to_scroll_region() {
    let mut screen = screen(80, 5);
    let mut parser = Parser::new();
    // Alt screen, scroll region rows 2-4, DECOM on, cup to (1,1).
    parser.advance(&mut screen, b"\x1b[?1049h\x1b[2;4r\x1b[?6h\x1b[1;1HX");
    screen.flush();
    // DECOM: (1,1) is relative to the region top (row index 1), so X lands
    // on line 1, not line 0.
    assert!(screen.origin_mode());
    assert_eq!(screen.line_text(1), "X");
}

#[test]
fn decrqm_reports_mode_state() {
    let s = parse(b"\x1b[?6h\x1b[?6$p", 80);
    assert_eq!(s.shared.pending_reply.as_deref(), Some(&b"\x1b[?6;1$y"[..]));
    // Mode 25 (cursor visible) defaults to set.
    let s = parse(b"\x1b[?25$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?25;1$y"[..])
    );
    // A recognized-but-reset mode reports 2 (not 0): SGR mouse (1006)
    // is off by default but is supported: tcell/lf query this.
    let s = parse(b"\x1b[?1006$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?1006;2$y"[..])
    );
    // Unknown mode reports not-recognized (0).
    let s = parse(b"\x1b[?999$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?999;0$y"[..])
    );
    // ANSI-mode DECRQM (`CSI 4$p` = IRM insert) reports 2 when reset.
    let s = parse(b"\x1b[4$p", 80);
    assert_eq!(s.shared.pending_reply.as_deref(), Some(&b"\x1b[4;2$y"[..]));
    // Mode 1045 (extended reverse wrap) is recognized and reset by default.
    let s = parse(b"\x1b[?1045$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?1045;2$y"[..])
    );
}

#[test]
fn decnkm_and_declrmm_modes() {
    // Application keypad (DECKPAM/DECNKM).
    let s = parse(b"\x1b[?66h", 80);
    assert!(s.application_keypad());
    let s = parse(b"\x1b[?66h\x1b[?66$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?66;1$y"[..])
    );
    // DECBKM backarrow + DEC 1035 numlock-ignore (DECRQM round-trips).
    let s = parse(b"\x1b[?67h", 80);
    assert!(s.backarrow());
    let s = parse(b"\x1b[?67h\x1b[?67$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?67;1$y"[..])
    );
    let s = parse(b"\x1b[?1035h", 80);
    assert!(s.numlock_ignored());
    let s = parse(b"\x1b[?1035h\x1b[?1035$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?1035;1$y"[..])
    );
    // DECLRMM is reset by default; DECSLRM requires it (`?69h`).
    let s = parse(b"\x1b[?69$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?69;2$y"[..])
    );
    let s = parse(b"\x1b[?69h\x1b[5;10s\x1b[?69$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?69;1$y"[..])
    );
    // `CSI ?69l` reverts the margins to full width.
    let s = parse(b"\x1b[?69h\x1b[5;10s\x1b[?69l", 80);
    assert_eq!((s.left_margin(), s.right_margin()), (0, 79));
}

#[test]
fn mouse_and_reverse_video_modes() {
    let s = parse(b"\x1b[?1002h\x1b[?1006h\x1b[?5h\x1b[?2026h", 80);
    assert_eq!(s.mouse_mode(), 1002);
    assert!(s.mouse_sgr());
    assert!(s.reverse_video());
    assert!(s.synchronized_output_active());
    // Setting 1003 replaces 1002.
    let s = parse(b"\x1b[?1002h\x1b[?1003h", 80);
    assert_eq!(s.mouse_mode(), 1003);
}

#[test]
fn combined_mouse_modes_sgr_and_tracking() {
    // htop's ncurses `mousemask` emits one combined CSI: `?1006;1000h`
    // (SGR protocol + button tracking). Both modes must apply, so a click
    // reports in SGR, not X10.
    let s = parse(b"\x1b[?1006;1000h", 80);
    assert_eq!(s.mouse_mode(), 1000);
    assert!(s.mouse_sgr());
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 2, 3, true).as_deref(),
        Some(&b"\x1b[<0;3;4M"[..])
    );
    // The combined reset clears both.
    let s = parse(b"\x1b[?1006;1000h\x1b[?1006;1000l", 80);
    assert_eq!(s.mouse_mode(), 0);
    assert!(!s.mouse_sgr());
}

#[test]
fn decscnm_reverse_video_swaps_default_colors() {
    // DECSCNM (`CSI ?5h`) reverses the default fg/bg only (vte
    // `DEC_REVERSE_IMAGE`), not indexed colors.
    let s = parse(b"\x1b[?5h", 80);
    let attrs = s.pen;
    let fg = s.resolve_fg(&attrs, 0xff0000, 0x0000ff);
    let bg = s.resolve_bg(&attrs, 0xff0000, 0x0000ff);
    assert_eq!(fg, 0x0000ff, "default fg swapped to the bg color");
    assert_eq!(bg, 0xff0000, "default bg swapped to the fg color");
}

#[test]
fn encode_mouse_sgr_and_x10() {
    // Mouse tracking off → no report.
    let s = parse(b"", 80);
    assert_eq!(s.encode_mouse(MouseButton::Left, 0, 0, true), None);

    // SGR (1006): click at cell (2,3) → `CSI <0;3;4M`, release → `m`.
    let s = parse(b"\x1b[?1002h\x1b[?1006h", 80);
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 2, 3, true).as_deref(),
        Some(&b"\x1b[<0;3;4M"[..])
    );
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 2, 3, false).as_deref(),
        Some(&b"\x1b[<0;3;4m"[..])
    );

    // X10 (no 1006): `CSI M Cb Cx Cy`.
    let s = parse(b"\x1b[?1002h", 80);
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 0, 0, true).as_deref(),
        Some(&b"\x1b[M !!"[..])
    );
}

#[test]
fn x10_mouse_stops_at_the_223_cell_limit() {
    // X10 encodes a coordinate as one byte, `32 + coord + 1`; past cell 222
    // it would wrap into control bytes, so the report is dropped instead.
    let s = parse(b"\x1b[?1002h", 80);
    assert!(
        s.encode_mouse(MouseButton::Left, 222, 0, true).is_some(),
        "cell 222 still fits in one byte"
    );
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 223, 0, true),
        None,
        "cell 223 would wrap"
    );

    // SGR carries the numbers as text, so it has no such limit.
    let s = parse(b"\x1b[?1002h\x1b[?1006h", 80);
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 223, 0, true).as_deref(),
        Some(&b"\x1b[<0;224;1M"[..])
    );
}

#[test]
fn cursor_blink_mode_12_and_decscusr_blink_codes() {
    // DEC 12 (cursor blink) is recognized and on by default (xterm's
    // blinking block cursor).
    let s = parse(b"\x1b[?12$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?12;1$y"[..])
    );
    // `CSI ?12h` sets it; `CSI ?12l` resets it.
    let s = parse(b"\x1b[?12h\x1b[?12$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?12;1$y"[..])
    );
    let s = parse(b"\x1b[?12h\x1b[?12l\x1b[?12$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?12;2$y"[..])
    );

    // DECSCUSR odd codes blink → DECRQSS ` q` reports the odd variant.
    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, b"\x1b[1 q\x1bP$q q\x1b\\");
    screen.flush();
    assert_eq!(screen.take_pending_reply().unwrap(), b"\x1bP1$r1 q\x1b\\");

    // Even code 2 is steady → code 2 (and clears a prior blink).
    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, b"\x1b[1 q\x1b[2 q\x1bP$q q\x1b\\");
    screen.flush();
    assert_eq!(screen.take_pending_reply().unwrap(), b"\x1bP1$r2 q\x1b\\");

    // DEC 12h + DECRQSS ` q` reports the blinking block (1).
    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, b"\x1b[?12h\x1bP$q q\x1b\\");
    screen.flush();
    assert_eq!(screen.take_pending_reply().unwrap(), b"\x1bP1$r1 q\x1b\\");
}

#[test]
fn cursor_blink_and_sgr_blink_accessors() {
    // DEC 12 `CSI ?12h/l` drives the `cursor_blink()` accessor (the host uses
    // it to run the cursor-blink tick; the trait layers `&& focused` on top).
    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, b"\x1b[?12h");
    screen.flush();
    assert!(screen.cursor_blink());
    parser.advance(&mut screen, b"\x1b[?12l");
    screen.flush();
    assert!(!screen.cursor_blink());

    // SGR 5 blink in a cell sets `has_blink()`; SGR 0 clears it.
    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, b"\x1b[5mA\x1b[0m");
    screen.flush();
    assert!(screen.has_blink(), "SGR 5 cell must report blink");
}

#[test]
fn show_cursor_restarts_blink() {
    // Force the global blink phase off (as if the ~500ms tick just flipped).
    while Phase::cursor_blink_on() {
        Phase::toggle_cursor_blink();
    }
    assert!(!Phase::cursor_blink_on());

    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, b"\x1b[?25l\x1b[?25h");
    screen.flush();
    assert!(screen.cursor_visible());
    assert!(
        Phase::cursor_blink_on(),
        "CSI ?25h must restart the cursor blink"
    );
}

#[test]
fn xtsave_xtrestore_modes() {
    let mut s = CellScreen::new(Grid::new(80, 0));
    // Set cursor blink, save it, reset it, restore it.
    send(&mut s, b"\x1b[?12h\x1b[?12s\x1b[?12l");
    assert!(!s.buf.flags.contains(TermFlags::CURSOR_BLINK));
    send(&mut s, b"\x1b[?12u");
    assert!(s.buf.flags.contains(TermFlags::CURSOR_BLINK));
}

#[test]
fn xtrestore_moves_only_the_modes_it_saved() {
    // XTSAVE records the listed modes; XTRESTORE puts them back. A mode that
    // was never saved keeps whatever value it has now -- a restore list is
    // not a request to reset everything on it.
    let mut s = parse(b"\x1b[?7h\x1b[?12h\x1b[?25h", 80);
    send(&mut s, b"\x1b[?12s"); // save blink only
    send(&mut s, b"\x1b[?12l\x1b[?25l"); // blink off, cursor hidden
    send(&mut s, b"\x1b[?7;12;25r"); // restore a list that includes an unsaved mode
    assert!(
        s.buf.flags.contains(TermFlags::CURSOR_BLINK),
        "blink was saved"
    );
    assert!(
        !s.buf.flags.contains(TermFlags::CURSOR_VISIBLE),
        "cursor visibility was never saved, so it stays hidden"
    );
    assert!(
        s.buf.flags.contains(TermFlags::WRAPAROUND),
        "wraparound was never saved, so the restore leaves it alone"
    );
}

#[test]
fn xtsave_restores_several_modes_at_once() {
    let mut s = parse(b"", 80);
    send(&mut s, b"\x1b[?7h\x1b[?12h\x1b[?25h\x1b[?7;12;25s");
    send(&mut s, b"\x1b[?7l\x1b[?12l\x1b[?25l");
    send(&mut s, b"\x1b[?7;12;25r");
    assert!(s.buf.flags.contains(TermFlags::CURSOR_BLINK));
    assert!(s.buf.flags.contains(TermFlags::CURSOR_VISIBLE));
    assert!(s.buf.flags.contains(TermFlags::WRAPAROUND));
}

#[test]
fn dec1004_focus_reporting() {
    // Focus reporting (DEC 1004): the host emits CSI I / CSI O on focus
    // change, gated by the mode (bubbletea's FocusEvent/BlurEvent).
    let (mut s, mut p) = fresh(80);
    p.advance(&mut s, b"\x1b[?1004h");
    assert_eq!(s.report_focus(true).as_deref(), Some(b"\x1b[I".as_slice()));
    assert_eq!(s.report_focus(false).as_deref(), Some(b"\x1b[O".as_slice()));
    // Disabled → no event.
    p.advance(&mut s, b"\x1b[?1004l");
    assert_eq!(s.report_focus(true), None);
}

#[test]
fn decrqm_unicode_core_mode_2027() {
    // ultraviolet (bubbletea) queries `CSI ?2027$p` to negotiate
    // grapheme-cluster width. jetfish is grapheme-aware, so it reports the
    // mode as reset-but-settable (2): ultraviolet then enables it.
    let s = parse(b"\x1b[?2027$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?2027;2$y"[..])
    );
    // Setting the mode reports set (1).
    let s = parse(b"\x1b[?2027h\x1b[?2027$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?2027;1$y"[..])
    );
}

#[test]
fn decrqm_in_band_resize_2048() {
    // Textual queries `CSI ?2048$p` before enabling in-band resize + pixel
    // mouse. Report recognized-but-reset (2), then set (1) after `h`.
    let s = parse(b"\x1b[?2048$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?2048;2$y"[..])
    );
    let s = parse(b"\x1b[?2048h\x1b[?2048$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?2048;1$y"[..])
    );
}

#[test]
fn mouse_1015_urxvt_tracked() {
    // Textual enables urxvt mouse (1015) alongside SGR (1006); tracked for
    // DECRQM fidelity, never emitted (1006 takes precedence).
    let s = parse(b"\x1b[?1015$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?1015;2$y"[..])
    );
    let s = parse(b"\x1b[?1015h\x1b[?1015$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?1015;1$y"[..])
    );
}

#[test]
fn dec1016_sgr_pixel_mouse() {
    // DEC 1016 reports 1-based pixel coordinates (xterm/herdr convention).
    // Cell (3,4) at 9x18 px → pixel (28,73) (0-based cell × size, then +1).
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_cell_size(9, 18);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b[?1002h\x1b[?1006h\x1b[?1016h");
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 3, 4, true).as_deref(),
        Some(b"\x1b[<0;28;73M".as_slice())
    );
    assert_eq!(
        s.encode_mouse(MouseButton::Left, 3, 4, false).as_deref(),
        Some(b"\x1b[<0;28;73m".as_slice())
    );
    // DECRQM reports set (1) after enabling; reset (2) by default.
    let s = parse(b"\x1b[?1016h\x1b[?1016$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?1016;1$y"[..])
    );
    let s = parse(b"\x1b[?1016$p", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(&b"\x1b[?1016;2$y"[..])
    );
}

#[test]
fn ss2_ss3_single_shift_uses_g2_g3() {
    // SS2/SS3 single shift selects G2/G3 for the next char only, then reverts.
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b*0\x1b+0"); // designate G2/G3 = DEC Special
    p.advance(&mut screen, b"a\x8eqa"); // SS2 shifts G2 for the 'q' only
    screen.flush();
    // 'q' via G2 (DEC) maps to a line-drawing char (─ U+2500).
    let text = screen.line_text(0);
    assert!(text.contains('\u{2500}'), "G2 char translated: {text:?}");
    assert!(text.contains('a'), "plain chars unchanged: {text:?}");
}

#[test]
fn ls2_ls3_locking_shift_invokes_g2_g3() {
    // ESC * 0 designates G2 = DEC Special Graphics; ESC n (LS2) shifts gl to
    // G2, so 'q' maps to ─. ESC o (LS3) shifts to G3; ESC + A designates G3
    // = British, so '#' maps to £.
    let s = parse(b"\x1b*0\x1bnq\x1b(B", 10);
    assert_eq!(s.line_text(0), "─");
    let s = parse(b"\x1b+A\x1bo#\x1b(B", 10);
    assert_eq!(s.line_text(0), "£");
}

/// Ask DECRQM for one mode.
///
/// `1` set, `2` reset, `0` not recognized.
fn decrqm(s: &mut CellScreen, private: bool, code: u16) -> u8 {
    let seq = if private {
        format!("\x1b[?{code}$p")
    } else {
        format!("\x1b[{code}$p")
    };
    send(s, seq.as_bytes());
    let reply = s.take_pending_reply().expect("DECRQM always answers");
    let text = String::from_utf8_lossy(&reply);
    let state = text
        .trim_end_matches("$y")
        .rsplit(';')
        .next()
        .expect("a state");
    state.parse().expect("a number")
}

#[test]
fn every_reportable_mode_round_trips_through_decrqm() {
    // DECRQM is how a program asks what the terminal actually accepted, so a
    // mode that sets but reads back as reset (or the other way round) makes
    // the application take the wrong branch. Walk the whole table instead of
    // spot-checking: query, set, query, reset, query.
    let mut checked = 0_usize;
    for private in [true, false] {
        let codes: Box<dyn Iterator<Item = u16>> = if private {
            Box::new(1..=1200)
        } else {
            Box::new(1..=200)
        };
        for code in codes {
            let mut s = parse(b"", 80);
            if decrqm(&mut s, private, code) == 0 {
                continue; // not a mode this terminal knows
            }
            checked += 1;

            let seq = |verb: char| {
                if private {
                    format!("\x1b[?{code}{verb}")
                } else {
                    format!("\x1b[{code}{verb}")
                }
            };

            send(&mut s, seq('h').as_bytes());
            let set = decrqm(&mut s, private, code);
            assert!(
                matches!(set, 1 | 3),
                "{}{code} does not read back as set (got {set})",
                if private { "?" } else { "" }
            );

            send(&mut s, seq('l').as_bytes());
            let reset = decrqm(&mut s, private, code);
            assert!(
                matches!(reset, 2 | 4),
                "{}{code} does not read back as reset (got {reset})",
                if private { "?" } else { "" }
            );
        }
    }
    // A floor, so a table that stops recognizing modes cannot make this test
    // pass by checking nothing.
    assert!(checked >= 20, "only {checked} modes were reportable");
}

#[test]
fn decrc_restores_the_saved_cell_and_origin_mode() {
    // Saving under DECOM records a viewport cell, not "row 2 of whatever the
    // region happens to be later". Leaving origin mode and moving the region
    // in between must not send the restore somewhere else.
    let mut s = screen(80, 6);
    send(&mut s, b"\x1b[2;4r\x1b[?6h\x1b[2;3H");
    send(&mut s, b"\x1b7"); // save: viewport (2,2), origin on
    send(&mut s, b"\x1b[?6l\x1b[1;6r\x1b[1;1H");
    assert!(!s.origin_mode());
    send(&mut s, b"\x1b8");
    assert!(s.origin_mode(), "DECRC restores the saved DECOM");
    send(&mut s, b"\x1b[6n");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[3;3R".as_slice()),
        "the cursor is back on the cell it was saved on"
    );
}

#[test]
fn decrc_after_a_margin_change_restores_the_same_cell() {
    // Same save, but the region shrinks while the cursor is away.
    let mut s = screen(80, 8);
    send(&mut s, b"\x1b[2;6r\x1b[?6h\x1b[3;4H"); // region row 3 -> viewport 3
    send(&mut s, b"\x1b7");
    send(&mut s, b"\x1b[3;7r\x1b[1;1H"); // different region, same mode
    send(&mut s, b"\x1b8\x1b[6n");
    // The cursor is back on viewport row 3 (0-based), which CPR reports
    // margin-relative as row 2 because DECOM was restored with it.
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[2;4R".as_slice()),
        "a margin change does not move the restored cursor"
    );
}

#[test]
fn decrc_round_trips_the_state_decsc_stores() {
    // Everything DECSC records -- position, origin mode, the pen, the
    // charset, DECSCA and the pending wrap -- comes back together. Scrambling
    // each of them between the save and the restore must not leave a residue.
    let mut s = screen(20, 6);
    send(&mut s, b"\x1b[2;4r\x1b[?6h\x1b[1;5H");
    send(&mut s, b"\x1b[1;38;5;196;4:3;58;5;21m");
    send(&mut s, b"\x1b(0\x1b[1\"q");

    let pen = s.pen;
    let scs = s.buf.scs;
    let dca = s.decsdca;
    assert!(s.origin_mode());

    send(&mut s, b"\x1b7"); // save
    send(
        &mut s,
        b"\x1b[0m\x1b(B\x1b[?6l\x1b[1;6r\x1b[1;1H\x1b[0\"q\x1b[?7l",
    );
    assert!(!s.origin_mode());
    send(&mut s, b"\x1b8"); // restore

    assert_eq!(s.pen, pen, "the pen came back");
    assert_eq!(s.buf.scs, scs, "the charset came back");
    assert_eq!(s.decsdca, dca, "the protection attribute came back");
    assert!(s.origin_mode(), "origin mode came back");

    // The restored charset maps this glyph, at the restored position:
    // region row 1 under DECOM is viewport row 1, column 5.
    send(&mut s, b"q");
    assert_eq!(s.line_text(1).trim_end(), "    ─");
}
