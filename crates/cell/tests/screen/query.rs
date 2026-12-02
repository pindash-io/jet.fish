// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Query replies: SCP, window ops, DECRQSS, and capability bundles.

use vtty::{Parser, Reply};

use super::*;

#[test]
fn scp_sets_character_path() {
    // `CSI Ps;Ps sp k`: set character path (bidi). rtl = 2, ltr = 1,
    // default 0; an out-of-range path is ignored.
    let s = parse(b"\x1b[2;1 k", 80);
    assert_eq!(s.char_path(), 2);
    let s = parse(b"\x1b[1 k", 80);
    assert_eq!(s.char_path(), 1);
    let s = parse(b"\x1b[3 k", 80);
    assert_eq!(s.char_path(), 0);
}

#[test]
fn xtwinoops_push_pop_title_and_report_text_pixels() {
    // `CSI 22 t` pushes the current title; `CSI 23 t` pops it back.
    let s = parse(b"\x1b]0;first\x07\x1b[22t\x1b]0;second\x07\x1b[23t", 80);
    assert_eq!(s.title(), Some("first"));
    // `CSI 16 t` reports the cell size in pixels (`CSI 6;h;w t`); with
    // the default 1×1 cell, that is `CSI 6;1;1 t` at cols 80.
    let mut s = parse(b"\x1b[16t", 80);
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[6;1;1t".as_slice())
    );
}

#[test]
fn decrqss_reports_scroll_region() {
    let mut screen = screen(80, 5);
    let mut parser = Parser::new();
    // Alt screen, DECSTBM rows 2-4, then DECRQSS: `DCS $ q r ST`.
    parser.advance(&mut screen, b"\x1b[?1049h\x1b[2;4r\x1bP$qr\x1b\\");
    screen.flush();
    // xterm/kitty/vte reply `{top};{bottom}r` (setting byte last).
    assert_eq!(
        screen.shared.pending_reply.as_deref(),
        Some(&b"\x1bP1$r2;4r\x1b\\"[..])
    );
}

#[test]
fn decrqss_reports_cursor_margins_and_page_length() {
    let mut screen = screen(80, 5);
    let mut parser = Parser::new();

    // DECSCUSR (`DCS $ q sp q ST`): default block cursor (blinking) → code 1.
    parser.advance(&mut screen, b"\x1bP$q q\x1b\\");
    screen.flush();
    let reply = screen.take_pending_reply().unwrap();
    assert_eq!(reply, b"\x1bP1$r1 q\x1b\\");

    // DECSLRM (`s`): full-width margins (0..79) → 1;80s.
    parser.advance(&mut screen, b"\x1bP$qs\x1b\\");
    screen.flush();
    let reply = screen.take_pending_reply().unwrap();
    assert_eq!(reply, b"\x1bP1$r1;80s\x1b\\");

    // DECRQSS `t`: tab stops (every 8 columns, 1-based).
    parser.advance(&mut screen, b"\x1bP$qt\x1b\\");
    screen.flush();
    let reply = screen.take_pending_reply().unwrap();
    assert_eq!(reply, b"\x1bP1$r9;17;25;33;41;49;57;65;73t\x1b\\");
}

#[test]
fn xtgettcap_queries_are_answered() {
    // XTGETTCAP: `DCS + q <hex cap> ST` → `DCS {0|1} + r <hex> ST`.
    let mut screen = screen(80, 5);
    let mut parser = Parser::new();

    // hex "indn" (fish's scroll-up capability probe) → success.
    parser.advance(&mut screen, b"\x1bP+q696e646e\x1b\\");
    screen.flush();
    let reply = screen.shared.pending_reply.take().unwrap();
    assert_eq!(reply, b"\x1bP1+r696e646e=1b5b257031256453\x1b\\");

    // hex "query-os-name" → success with the os name (hex-encoded).
    parser.advance(&mut screen, b"\x1bP+q71756572792d6f732d6e616d65\x1b\\");
    screen.flush();
    let reply = screen.shared.pending_reply.take().unwrap();
    assert!(reply.starts_with(b"\x1bP1+r71756572792d6f732d6e616d65="));

    // unknown cap → failure (0), not silence.
    parser.advance(&mut screen, b"\x1bP+q787878\x1b\\"); // hex "xxx"
    screen.flush();
    assert_eq!(
        screen.shared.pending_reply.take().as_deref(),
        Some(&b"\x1bP0+r756e737570706f72746564\x1b\\"[..])
    );

    // Boolean capability (`am`) → success with no `=value`.
    parser.advance(&mut screen, b"\x1bP+q616d\x1b\\"); // hex "am"
    screen.flush();
    assert_eq!(
        screen.shared.pending_reply.take().as_deref(),
        Some(&b"\x1bP1+r616d\x1b\\"[..])
    );

    // Truecolor (`RGB`) and underline styles (`Smulx`): the two nvim
    // probes: are answered with their terminfo values.
    parser.advance(&mut screen, b"\x1bP+q524742\x1b\\"); // hex "RGB"
    screen.flush();
    assert_eq!(
        screen.shared.pending_reply.take().as_deref(),
        Some(&b"\x1bP1+r524742=382f382f38\x1b\\"[..]) // "8/8/8"
    );
    parser.advance(&mut screen, b"\x1bP+q536d756c78\x1b\\"); // "Smulx"
    screen.flush();
    assert_eq!(
        screen.shared.pending_reply.take().as_deref(),
        Some(&b"\x1bP1+r536d756c78=1b5b343a25703125646d\x1b\\"[..])
    );
}

#[test]
fn xtgettcap_tc_boolean_and_setulc() {
    let mut screen = screen(80, 5);
    let mut parser = Parser::new();

    // `Tc` (truecolor) is a boolean cap → bare key, no `=value`.
    parser.advance(&mut screen, b"\x1bP+q5463\x1b\\");
    screen.flush();
    assert_eq!(
        screen.shared.pending_reply.take().as_deref(),
        Some(&b"\x1bP1+r5463\x1b\\"[..])
    );

    // `Setulc` (set underline color) → string value.
    parser.advance(&mut screen, b"\x1bP+q536574756c63\x1b\\");
    screen.flush();
    let reply = screen.shared.pending_reply.take().unwrap();
    assert!(reply.starts_with(b"\x1bP1+r536574756c63="), "{reply:?}");
}

#[test]
fn xtgettcap_multi_cap_splits() {
    // nvim/herdr terminfo probe: `Tc;RGB;setrgbf;setrgbb` in one request.
    let mut screen = screen(80, 5);
    let mut parser = Parser::new();
    let caps = b"Tc;RGB;setrgbf;setrgbb";
    let hex: String = caps.iter().map(|b| format!("{b:02x}")).collect();
    parser.advance(&mut screen, format!("\x1bP+q{hex}\x1b\\").as_bytes());
    screen.flush();
    let reply = screen.take_pending_reply().unwrap();

    // Four success replies, in query order, matching the single-cap answers.
    let caps: [&[u8]; 4] = [b"Tc", b"RGB", b"setrgbf", b"setrgbb"];
    let expected: Vec<u8> = caps
        .iter()
        .flat_map(|cap| {
            Reply::termcap(cap, 80, 5, b"jetfish", std::env::consts::OS.as_bytes())
                .as_bytes()
                .to_vec()
        })
        .collect();
    assert_eq!(reply, expected);
    assert_eq!(reply.iter().filter(|&&b| b == b'\x1b').count(), 8); // 4 STs
}

#[test]
fn burst_queries_accumulate_replies() {
    // asciinema's `INSPECT_QUERY` sends XTVERSION + OSC 10/11 + OSC 4 +
    // da in one chunk; every reply must survive (not just the last).
    let (mut screen, mut parser) = fresh(80);
    parser.advance(
        &mut screen,
        b"\x1b[>0q\x1b]10;?\x07\x1b]11;?\x07\x1b]4;0;?\x07\x1b[c",
    );
    screen.flush();
    let reply = screen.take_pending_reply().unwrap();
    let reply = String::from_utf8(reply).unwrap();
    assert!(
        reply.contains(&format!(
            "\x1bP>|jetfish {}\x1b\\",
            jetfish_command::TERMINAL_VERSION
        )),
        "{reply}"
    );
    assert!(reply.contains("\x1b]10;rgb:"), "{reply}");
    assert!(reply.contains("\x1b]11;rgb:"), "{reply}");
    assert!(reply.contains("\x1b]4;0;rgb:"), "{reply}");
    assert!(reply.contains("\x1b[?1;2;4c"), "{reply}");
}

#[test]
fn csi_8_t_requests_resize() {
    let mut screen = screen(80, 24);
    let mut parser = Parser::new();
    parser.advance(&mut screen, b"\x1b[8;48;199t");
    screen.flush();
    assert_eq!(screen.take_requested_resize(), Some(Grid::new(199, 48)));
    assert_eq!(screen.take_requested_resize(), None);
}

#[test]
fn modify_other_keys_query_is_not_sgr() {
    // crush sends `CSI ? 4 m` (xterm modifyOtherKeys query): it must reply,
    // not be treated as SGR 4 (underline).
    let s = parse(b"\x1b[?4m", 80);
    assert_eq!(s.shared.pending_reply.as_deref(), Some(&b"\x1b[>4;0m"[..]));
    // After enabling via the `>` set form, the query reports on (1).
    let s = parse(b"\x1b[>4;1m\x1b[?4m", 80);
    assert_eq!(s.shared.pending_reply.as_deref(), Some(&b"\x1b[>4;1m"[..]));
    // The query must not set the underline pen.
    let s = parse(b"\x1b[?4mX", 80);
    assert!(
        !s.visible_cells_at(0).cells[0].attrs(&s.styles).underline(),
        "CSI ?4m must not set SGR underline"
    );
}

#[test]
fn crush_capability_bundle_replies() {
    // crush's QueryCmd writes DA1 + modifyOtherKeys query + DECRQM(1004)
    // in one burst; a "smart" terminal also gets XTVERSION + pixel size.
    let s = parse(b"\x1b[c\x1b[?4m\x1b[?1004$p\x1b[>q\x1b[14t", 80);
    assert_eq!(
        s.shared.pending_reply.as_deref(),
        Some(
            format!(
                "\x1b[?1;2;4c\x1b[>4;0m\x1b[?1004;2$y\x1bP>|jetfish {}\x1b\\\x1b[4;1;80t",
                jetfish_command::TERMINAL_VERSION
            )
            .as_bytes()
        )
    );
    // Pixel size (CSI 14 t): with a 9x18 cell, 80 cols, 24 rows →
    // the reply uses code 4 (CSI 4;18*24;9*80 t = CSI 4;432;720 t).
    let mut s = screen(80, 24);
    s.set_cell_size(9, 18);
    send(&mut s, b"\x1b[14t");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[4;432;720t".as_slice())
    );
}

#[test]
fn in_band_resize_report_format() {
    // Textual parses `CSI 48;lines;cols;pixel_lines;pixel_cols t`.
    let mut s = screen(80, 24);
    s.set_cell_size(9, 18);
    assert_eq!(s.in_band_resize_report(720, 432), None); // off by default
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b[?2048h");
    assert_eq!(
        s.in_band_resize_report(720, 432)
            .as_ref()
            .map(|s| s.as_bytes()),
        Some(&b"\x1b[48;24;80;432;720t"[..]) // rows=24 cols=80, 720x432 px
    );
}

#[test]
fn decxcpr_extended_cursor_position() {
    // `CSI ?6n` (DECXCPR) replies with the `?` prefix so ultraviolet can
    // disambiguate it from the plain-CPR/modified-F3 ambiguity.
    let mut s = screen(80, 24);
    send(&mut s, b"\x1b[2;3H\x1b[?6n");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[?2;3R".as_slice())
    );
    // Plain CPR (`CSI 6n`) keeps the non-prefixed form.
    let mut s = screen(80, 24);
    send(&mut s, b"\x1b[2;3H\x1b[6n");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[2;3R".as_slice())
    );
}

#[test]
fn cpr_reports_viewport_row_not_absolute_line() {
    // With scrollback, `cursor_y` is the absolute line; CPR must report the
    // viewport-relative 1-based row instead.
    let mut s = screen(80, 3);
    // Fill 5 lines → scrollback 2 + viewport 3.
    send(&mut s, b"a\r\nb\r\nc\r\nd\r\ne");
    // cup to viewport row 2, col 3 (absolute line 3), then CPR.
    send(&mut s, b"\x1b[2;3H\x1b[6n");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[2;3R".as_slice()),
        "CPR row is viewport-relative, not the scrollback line"
    );
}

#[test]
fn cpr_under_decom_reports_scroll_region_relative() {
    // Origin mode makes CPR relative to the scroll region's top-left, not
    // the viewport.
    let mut s = screen(80, 6);
    let mut p = Parser::new();
    // Scroll region rows 3..5, DECSLRM cols 5..10, origin mode.
    p.advance(&mut s, b"\x1b[3;5r\x1b[?69h\x1b[5;10s\x1b[?6h");
    // cup to region row 2, col 2 (viewport row 4, col 6 0-based).
    send(&mut s, b"\x1b[2;2H\x1b[6n");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[2;2R".as_slice()),
        "CPR under DECOM is scroll-region relative"
    );
}

#[test]
fn device_attributes_answer_their_own_query() {
    // DA1 (`CSI c`) and DA2 (`CSI > c`) are separate questions with separate
    // answers: tmux sends both at startup and treats a DA2 answered in DA1
    // form as the shell printing the leftovers.
    let mut s = parse(b"\x1b[c", 80);
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[?1;2;4c".as_slice()),
        "plain CSI c is DA1"
    );

    let mut s = parse(b"\x1b[>c", 80);
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[>0;136;0c".as_slice()),
        "CSI > c is DA2, not DA1"
    );

    // DA3 is its own DCS-sided reply.
    let mut s = parse(b"\x1b[=c", 80);
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1bP!|00000000\x1b\\".as_slice()),
        "CSI = c is DA3"
    );
}

#[test]
fn device_attributes_with_a_marker_or_parameter_stay_unanswered() {
    // DA2 is defined for `Ps = 0`. Probing forms carry a marker or a
    // parameter and must produce no reply at all -- a reply here is read by
    // the shell as typed input.
    for seq in [
        &b"\x1b[>1c"[..],
        &b"\x1b[>999c"[..],
        &b"\x1b[?c"[..],
        &b"\x1b[?1;2c"[..],
    ] {
        let mut s = parse(seq, 80);
        assert_eq!(s.take_pending_reply(), None, "{seq:?} must not be answered");
    }

    // The unanswered forms paint nothing either.
    let s = parse(b"\x1b[>1c\x1b[?c", 80);
    assert_eq!(s.line_text(0).trim_end(), "");
}

#[test]
fn device_attribute_replies_carry_no_nul() {
    // `sizeof` instead of `sizeof - 1` once appended the string's terminator,
    // and the child read that 0x00 as Ctrl-Space.
    for seq in [&b"\x1b[c"[..], b"\x1b[>c", b"\x1b[=c"] {
        let mut s = parse(seq, 80);
        let reply = s.take_pending_reply().expect("a DA reply");
        assert!(
            !reply.contains(&0),
            "{seq:?} reply {reply:?} must not carry a NUL"
        );
    }
}

/// The parameters of a DECRQSS `m` reply, as emitted.
fn sgr_reply_params(reply: &str) -> Vec<&str> {
    reply
        .trim_start_matches("\x1bP1$r")
        .trim_end_matches("m\x1b\\")
        .split(';')
        .filter(|p| !p.is_empty())
        .collect()
}

#[test]
fn decrqss_sgr_reports_every_attribute_it_stores() {
    // `DCS $ q m` is how an application saves the pen (nvim probes it before
    // setting undercurl). An attribute the terminal stores but does not
    // report is silently lost when the reply is played back.
    for (set, code) in [
        (&b"\x1b[1m"[..], "1"),
        (b"\x1b[2m", "2"),
        (b"\x1b[3m", "3"),
        (b"\x1b[4m", "4"),
        (b"\x1b[4:3m", "4:3"),
        (b"\x1b[5m", "5"),
        (b"\x1b[7m", "7"),
        (b"\x1b[8m", "8"),
        (b"\x1b[9m", "9"),
        (b"\x1b[53m", "53"),
        (b"\x1b[38;5;196m", "38;5;196"),
        (b"\x1b[48;2;1;2;3m", "48;2;1;2;3"),
        (b"\x1b[58;5;21m", "58;5;21"),
    ] {
        let mut s = parse(b"", 80);
        send(&mut s, set);
        send(&mut s, b"\x1bP$qm\x1b\\");
        let reply = s.take_pending_reply().expect("a DECRQSS reply");
        let reply = String::from_utf8_lossy(&reply).into_owned();
        let params = sgr_reply_params(&reply);
        let want: Vec<&str> = code.split(';').collect();
        assert!(
            params.windows(want.len()).any(|w| w == want.as_slice()),
            "{code} is stored but the reply {params:?} does not carry it"
        );
    }
}

#[test]
fn operating_status_reports_ok() {
    // `CSI 5 n` asks "are you there": a terminal answers `CSI 0 n`. vim and
    // tmux send it at startup, and an unanswered probe stalls them.
    let mut s = parse(b"\x1b[5n", 80);
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[0n".as_slice()),
        "operating status is 0 (ready)"
    );

    // The cursor-position report is the other status query, and it must not
    // be confused with it.
    let mut s = parse(b"\x1b[6n", 80);
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b[1;1R".as_slice())
    );

    // An unknown status code is not answered at all.
    let mut s = parse(b"\x1b[99n", 80);
    assert_eq!(s.take_pending_reply(), None);
}

#[test]
fn queries_do_not_change_the_screen() {
    // A query is a read: it must answer and leave the screen, the cursor and
    // the pen exactly as they were. Anything else corrupts a program that
    // probes mid-frame.
    // Ends with a non-default pen still active: a query that resets it shows
    // up in the comparison below.
    let seed = b"ab\xe4\xb8\xadc\r\n\x1b[1;31;44mde\x1b[0m fg\r\nhijk\x1b[1;35m";
    let queries: &[&[u8]] = &[
        b"\x1b[c",              // DA1
        b"\x1b[>c",             // DA2
        b"\x1b[=c",             // DA3
        b"\x1b[5n",             // operating status
        b"\x1b[6n",             // CPR
        b"\x1b[?6n",            // DECXCPR
        b"\x1b[>0q",            // XTVERSION
        b"\x1bP$qm\x1b\\",      // SGR
        b"\x1bP$qr\x1b\\",      // scroll region
        b"\x1bP$q q\x1b\\",     // cursor style
        b"\x1b[?25$p",          // DECRQM
        b"\x1b[4$p",            // DECRQM, ANSI namespace
        b"\x1bP+q524742\x1b\\", // XTGETTCAP
        b"\x1b[16t",            // cell size in pixels
    ];

    for query in queries {
        let mut s = parse(seed, 80);
        let before: Vec<String> = (0..6).map(|row| s.line_text(row)).collect();
        let (row, col) = (s.cursor_row(), s.cursor_col());
        let pen = s.pen;
        let flags = s.buf.flags;

        send(&mut s, query);

        let reply = s.take_pending_reply();
        let Some(reply) = reply else {
            unreachable!("{query:?} was not answered")
        };
        // A reply is CSI/DCS plus printable ASCII: a stray NUL is read by the
        // child as Ctrl-Space.
        assert!(
            reply
                .iter()
                .all(|&b| (0x20..=0x7e).contains(&b) || b == 0x1b),
            "{query:?} replied with a non-printable byte: {reply:?}"
        );
        assert!(
            !reply.contains(&0),
            "{query:?} replied with a NUL: {reply:?}"
        );
        let after: Vec<String> = (0..6).map(|row| s.line_text(row)).collect();
        assert_eq!(after, before, "{query:?} changed the screen");
        assert_eq!(
            (s.cursor_row(), s.cursor_col()),
            (row, col),
            "{query:?} moved the cursor"
        );
        assert_eq!(s.pen, pen, "{query:?} changed the pen");
        assert_eq!(s.buf.flags, flags, "{query:?} changed the modes");
    }
}

#[test]
fn the_decrqss_sgr_reply_reproduces_the_pen() {
    // Setting SGR, asking for it and applying the answer must land on the same
    // pen: the reply is a complete encoding of the state, not a summary. This
    // catches an attribute that is reported in the wrong form as well as one
    // that is missing.
    let cases: &[&[u8]] = &[
        b"\x1b[1m",
        b"\x1b[2m",
        b"\x1b[3m",
        b"\x1b[4m",
        b"\x1b[4:2m",
        b"\x1b[4:3m",
        b"\x1b[5m",
        b"\x1b[7m",
        b"\x1b[8m",
        b"\x1b[9m",
        b"\x1b[53m",
        b"\x1b[1;3;4:3;7m",
        b"\x1b[38;5;196m",
        b"\x1b[48;2;1;2;3m",
        b"\x1b[58;5;21m",
        b"\x1b[1;38;2;255;0;0;48;5;17;58;2;9;9;9m",
        b"\x1b[0m",
    ];

    for set in cases {
        let mut want = parse(b"", 80);
        send(&mut want, set);

        let mut got = parse(b"", 80);
        send(&mut got, set);
        send(&mut got, b"\x1bP$qm\x1b\\");
        let reply = got.take_pending_reply().expect("a DECRQSS reply");
        let text = String::from_utf8_lossy(&reply).into_owned();
        let body = text
            .trim_start_matches("\x1bP1$r")
            .trim_end_matches("\x1b\\")
            .to_owned();

        // Clear the pen, then apply the reply the way a program would.
        send(&mut got, b"\x1b[0m");
        send(&mut got, format!("\x1b[{body}").as_bytes());
        assert_eq!(got.pen, want.pen, "{set:?} came back as {body:?}");
    }
}
