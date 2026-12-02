// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! OSC handling: title, clipboard, hyperlinks, and the bell flag.

use jetfish_protocol::{Activity, Progress};
use vtty::Parser;
use vtty::StatusState;

use super::*;

#[test]
fn osc_title_and_clipboard() {
    let s = parse(b"\x1b]0;my title\x1b\\\x1b]52;c;aGVsbG8=\x1b\\", 80);
    assert_eq!(s.title(), Some("my title"));
    assert_eq!(
        s.shared.clipboard.payload.as_deref(),
        Some(b"aGVsbG8=".as_slice())
    );
}

#[test]
fn bel_sets_pending_flag() {
    let mut s = parse(b"a\x07b", 80);
    assert!(s.take_bell());
    assert!(!s.take_bell());
}

#[test]
fn osc8_hyperlink_open_and_close() {
    let s = parse(b"\x1b]8;;https://example.com\x1b\\", 80);
    assert_eq!(s.hyperlink(), Some("https://example.com"));
    let s = parse(b"\x1b]8;;https://example.com\x1b\\\x1b]8;;\x1b\\", 80);
    assert_eq!(s.hyperlink(), None);
}

#[test]
fn osc8_hyperlink_two_part_form() {
    // Non-canonical `OSC 8;URI` (params omitted) is also accepted.
    let s = parse(b"\x1b]8;https://example.com\x1b\\", 80);
    assert_eq!(s.hyperlink(), Some("https://example.com"));
}

#[test]
fn osc_133_and_osc_9_4_drive_activity_state() {
    let mut screen = screen(80, 5);
    let mut parser = Parser::new();
    assert_eq!(screen.activity(), Activity::Unknown);

    // C → running.
    parser.advance(&mut screen, b"\x1b]133;C\x1b\\");
    screen.flush();
    assert_eq!(screen.activity(), Activity::Running);

    // D (exit) → idle.
    parser.advance(&mut screen, b"\x1b]133;D;0\x1b\\");
    screen.flush();
    assert_eq!(screen.activity(), Activity::Idle);

    // C → running, then A (fresh prompt) → idle.
    parser.advance(&mut screen, b"\x1b]133;C\x07\x1b]133;A\x07");
    screen.flush();
    assert_eq!(screen.activity(), Activity::Idle);

    // OSC 9;4 progress: percent (1) and indeterminate (0) = running,
    // done (2) = idle (`vtty_screen` Progress semantics).
    parser.advance(&mut screen, b"\x1b]9;4;1;50\x1b\\");
    screen.flush();
    assert_eq!(screen.activity(), Activity::Running);
    assert_eq!(screen.progress(), Progress::Percent(50));
    parser.advance(&mut screen, b"\x1b]9;4;2\x07");
    screen.flush();
    assert_eq!(screen.activity(), Activity::Idle);
    assert_eq!(screen.progress(), Progress::Done);
}

#[test]
fn osc_9_4_progress_states() {
    let s = parse(b"\x1b]9;4;0\x07", 80);
    assert_eq!(s.progress(), Progress::Indeterminate);
    let s = parse(b"\x1b]9;4;1;150\x07", 80);
    assert_eq!(s.progress(), Progress::Percent(100));
    let s = parse(b"\x1b]9;4;2\x07", 80);
    assert_eq!(s.progress(), Progress::Done);
    let s = parse(b"\x1b]9;4;3\x07", 80);
    assert_eq!(s.progress(), Progress::Error);
    let s = parse(b"\x1b]9;4;9\x07", 80);
    assert_eq!(s.progress(), Progress::Hidden);
}

#[test]
fn osc9_and_777_queue_notifications() {
    // OSC 9;<msg> and OSC 777;notify;<title>;<body>.
    let mut s = parse(b"\x1b]9;hello\x1b\\", 80);
    assert_eq!(s.take_notification().as_deref(), Some("hello"));
    assert_eq!(s.take_notification(), None);
    let mut s = parse(b"\x1b]777;notify;title;body\x1b\\", 80);
    assert_eq!(s.take_notification().as_deref(), Some("title: body"));
}

#[test]
fn osc9_conemu_commands_are_not_notifications() {
    // ConEmu uses `OSC 9;<command>[;<data>]`; only a free-form second param
    // is an iTerm2 notification. A tab title must not raise a notification.
    let mut s = parse(b"\x1b]9;3;mytab\x1b\\", 80);
    assert_eq!(s.take_notification(), None);
    let mut s = parse(b"\x1b]9;1\x1b\\", 80);
    assert_eq!(s.take_notification(), None);
    let mut s = parse(b"\x1b]9;2;msg\x1b\\", 80);
    assert_eq!(s.take_notification(), None);
    // A free-form OSC 9 message is still a notification.
    let mut s = parse(b"\x1b]9;hello\x1b\\", 80);
    assert_eq!(s.take_notification().as_deref(), Some("hello"));
}

#[test]
fn hyperlink_is_stored_per_cell() {
    let s = parse(b"ab\x1b]8;;https://x.com\x1b\\cd\x1b]8;;\x1b\\e", 80);
    let cells = s.visible_cells_at(0);
    // a, b: no link; c, d: linked; e: no link.
    assert_eq!(cells.hyperlink(0), None);
    assert_eq!(cells.hyperlink(2), Some("https://x.com"));
    assert_eq!(cells.hyperlink(4), None);
}

#[test]
fn hyperlink_uri_with_semicolon_is_not_truncated() {
    // vte rebuilds the URI from params[2..] joined by ';', so a URI with
    // semicolons survives (our old `params.last()` truncated it). `a` is
    // printed before the link opens, so only `b` carries the URL.
    let s = parse(b"a\x1b]8;;https://x.com/a;b;c\x1b\\b", 80);
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.hyperlink(0), None);
    assert_eq!(cells.hyperlink(1), Some("https://x.com/a;b;c"));
}

#[test]
fn fd_hyperlink_and_color_output() {
    // fd's exact entry shape: OSC 8 open (file://host/percent-encoded
    // path) + SGR bold-blue + basename + SGR reset + OSC 8 close. The
    // URL is stored verbatim (percent-encoding is fd's, not ours).
    let s = parse(
        b"\x1b]8;;file://host/home/user/code/main.rs\x1b\\\x1b[1;34mcode/main.rs\x1b[0m\x1b]8;;\x1b\\",
        80,
    );
    assert_eq!(s.line_text(0), "code/main.rs");
    let cells = s.visible_cells_at(0);
    assert_eq!(
        cells.hyperlink(0),
        Some("file://host/home/user/code/main.rs")
    );
    assert!(cells[0].attrs(&s.styles).bold(), "SGR 1 from lscolors");
}

#[test]
fn osc8_hyperlink_text_is_not_eaten_at_line_start() {
    // eza `--hyperlink always` puts the OSC 8 open at the very start of the
    // line; the hyperlinked filename must survive intact. Both the cell
    // materialization and the clustered line text must keep the first char.
    let s = parse(b"\x1b]8;;file://x/dirs-ext\x1b\\dirs-ext\x1b]8;;\x1b\\", 80);
    let text: String = s.visible_cells_at(0).iter().map(|c| c.ch()).collect();
    assert_eq!(text, "dirs-ext");
    assert_eq!(s.line_text(0), "dirs-ext");
}

#[test]
fn osc8_multiline_onlcr_keeps_first_char() {
    let mut s = CellScreen::new(Grid::new(80, 0));
    let input = b"\x1b]8;;file://x/a\x1b\\abc\x1b]8;;\x1b\\\r\n\x1b]8;;file://x/b\x1b\\def\x1b]8;;\x1b\\\r\n";
    send(&mut s, input);
    assert_eq!(s.line_text(0), "abc");
    assert_eq!(s.line_text(1), "def");
}

#[test]
fn osc99_and_osc777_desktop_notifications() {
    // OSC 99 (kitty): `p=title` sets the title; a `p=?` query is ignored.
    let mut s = parse(b"\x1b]99;Crush;i=crush-1:p=title\x07", 80);
    assert_eq!(s.take_notification().as_deref(), Some("Crush"));
    let s = parse(b"\x1b]99;;i=crush-1:p=?\x07", 80);
    assert!(s.shared.pending_reply.is_none());
    // OSC 777 (urxvt notify): title + body are joined.
    let mut s = parse(b"\x1b]777;notify;Crush;hello\x07", 80);
    assert_eq!(s.take_notification().as_deref(), Some("Crush: hello"));
}

#[test]
fn osc8_hyperlink_with_id_param() {
    // glamour emits `OSC 8;id=N;URI` (a param before the URI). The `id=` is
    // skipped; the URI is everything after the second `;`.
    let s = parse(b"\x1b]8;id=123;https://example.com\x07", 80);
    assert_eq!(s.hyperlink(), Some("https://example.com"));
    let s = parse(b"a\x1b]8;id=1;https://x.com\x07b\x1b]8;;\x07c", 80);
    let cells = s.visible_cells_at(0);
    let link = cells.hyperlink_arc(1);
    assert_eq!(
        link.as_deref().map(|h| h.uri.as_str()),
        Some("https://x.com")
    );
    assert_eq!(link.as_deref().and_then(|h| h.id.as_deref()), Some("1"));
    assert_eq!(cells.hyperlink(0), None);
    assert_eq!(cells.hyperlink(2), None);
    // Empty `id=` is treated as no id.
    let s = parse(b"a\x1b]8;id=;https://x.com\x07b", 80);
    let cells = s.visible_cells_at(0);
    let link = cells.hyperlink_arc(1);
    assert_eq!(
        link.as_deref().map(|h| h.uri.as_str()),
        Some("https://x.com")
    );
    assert_eq!(link.as_deref().and_then(|h| h.id.as_deref()), None);
    // An empty URI with an `id=` is invalid: the link
    // stays closed rather than closing with a dangling id.
    let s = parse(b"a\x1b]8;;https://x.com\x07b\x1b]8;id=1;\x07c", 80);
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.hyperlink(1), Some("https://x.com"));
    assert_eq!(cells.hyperlink(2), Some("https://x.com"));
}

#[test]
fn program_status_osc_7501_is_routed_and_stored() {
    // OSC 7501 (Program Status Protocol) is a `Perform` extension plugin:
    // the screen's `osc_dispatch` routes it before the built-in OSC handler
    // and stores the typed report.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    p.advance(
        &mut s,
        b"\x1b]7501;state=working:app=brew:title=SGVsbG8=\x1b\\",
    );
    let status = s
        .shared
        .program_status
        .clone()
        .expect("OSC 7501 report stored");
    assert_eq!(status.state, StatusState::Working);
    assert_eq!(status.app.as_deref(), Some("brew"));
    assert_eq!(status.title.as_deref(), Some("Hello"));

    // A non-7501 OSC must still fall through to the built-in handler.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]0;my title\x07");
    assert_eq!(s.title(), Some("my title"));
    assert_eq!(s.shared.program_status, None);
}

#[test]
fn osc_title_edge_cases() {
    // An empty title is stored as "" (the host shows its own name).
    let s = parse(b"\x1b]2;\x1b\\", 80);
    assert_eq!(s.title(), Some(""));

    // The string ends at BEL and at ST alike.
    let s = parse(b"\x1b]2;bell\x07", 80);
    assert_eq!(s.title(), Some("bell"));
    let s = parse(b"\x1b]2;st\x1b\\", 80);
    assert_eq!(s.title(), Some("st"));
}

#[test]
fn osc_title_keeps_a_0x9c_byte_inside_utf8() {
    // U+2733 is E2 9C B3. 0x9C is a data byte in UTF-8; it only ends a
    // string in 8-bit C1 mode, which this terminal never enters.
    let s = parse(b"\x1b]2;a\xe2\x9c\xb3b\x1b\\", 80);
    assert_eq!(s.title(), Some("a\u{2733}b"));

    // A bare 0x9C outside a UTF-8 sequence is a C1 ST and terminates.
    let s = parse(b"\x1b]2;x\x9cy", 80);
    assert_eq!(s.title(), Some("x"), "0x9C alone ends the string");
}

#[test]
fn osc_title_hex_mode_is_opt_in() {
    // The default mode is UTF-8: a title that happens to look like hex is
    // taken literally.
    let s = parse(b"\x1b]2;abc\x07", 80);
    assert_eq!(s.title(), Some("abc"));

    // xtitlemodes 0 asks for hex, and only then is it decoded.
    let s = parse(b"\x1b[>0t\x1b]2;616263\x07", 80);
    assert_eq!(s.title(), Some("abc"));
}

#[test]
fn osc52_query_is_refused_by_default() {
    // The default policy is copy-only: a read is refused outright, which is
    // what keeps a hostile program from exfiltrating the user's clipboard.
    let mut s = parse(b"\x1b]52;c;aGVsbG8=\x1b\\", 80);
    assert_eq!(
        s.shared.clipboard.payload.as_deref(),
        Some(b"aGVsbG8=".as_slice()),
        "the copy is stored (still base64, the host decodes it)"
    );

    send(&mut s, b"\x1b]52;c;?\x1b\\");
    assert_eq!(
        s.shared.clipboard.pending_query, None,
        "a refused query never reaches the host"
    );
    assert_eq!(
        s.shared.clipboard.payload.as_deref(),
        Some(b"aGVsbG8=".as_slice()),
        "a query does not overwrite what was copied"
    );
}

#[test]
fn osc52_query_reaches_the_host_when_the_policy_allows_it() {
    let mut s = parse(b"", 80);
    s.shared.clipboard.policy = jetfish_command::Osc52::CopyPaste;
    send(&mut s, b"\x1b]52;c;?\x1b\\");
    assert_eq!(
        s.shared.clipboard.pending_query,
        Some(b'c'),
        "the host answers the query from its own clipboard"
    );
    assert_eq!(s.shared.clipboard.payload, None, "a query copies nothing");

    // OnlyPaste is the mirror image: the query works, the copy is dropped.
    let mut s = parse(b"", 80);
    s.shared.clipboard.policy = jetfish_command::Osc52::OnlyPaste;
    send(&mut s, b"\x1b]52;c;aGVsbG8=\x1b\\");
    assert_eq!(s.shared.clipboard.payload, None, "the copy is refused");
    send(&mut s, b"\x1b]52;c;?\x1b\\");
    assert_eq!(s.shared.clipboard.pending_query, Some(b'c'));

    // Disabled is both.
    let mut s = parse(b"", 80);
    s.shared.clipboard.policy = jetfish_command::Osc52::Disabled;
    send(&mut s, b"\x1b]52;c;aGVsbG8=\x1b\\\x1b]52;c;?\x1b\\");
    assert_eq!(s.shared.clipboard.payload, None);
    assert_eq!(s.shared.clipboard.pending_query, None);
}

#[test]
fn osc52_selections_and_terminators() {
    // PRIMARY and SECONDARY are accepted as well as CLIPBOARD; the selection
    // byte is what the host routes on.
    let s = parse(b"\x1b]52;p;cHJpbWFyeQ==\x07", 80);
    assert_eq!(
        s.shared.clipboard.payload.as_deref(),
        Some(b"cHJpbWFyeQ==".as_slice()),
        "BEL terminates as well as ST"
    );

    // An unknown selection is not a clipboard nothing.
    let s = parse(b"\x1b]52;q;aGVsbG8=\x1b\\", 80);
    assert_eq!(s.shared.clipboard.payload, None, "only c, p, s are valid");

    // A missing selection is not one either.
    let s = parse(b"\x1b]52;aGVsbG8=\x1b\\", 80);
    assert_eq!(s.shared.clipboard.payload, None);

    // An empty payload is stored empty, which the host copies as a clear
    // (xterm's `OSC 52 ; Pc ;` writes an empty clipboard the same way).
    let s = parse(b"\x1b]52;c;\x1b\\", 80);
    assert_eq!(
        s.shared.clipboard.payload.as_deref(),
        Some(b"".as_slice()),
        "an empty copy reaches the host as an empty payload"
    );
}

#[test]
fn osc52_payload_is_not_capped() {
    // A fixed escape buffer has to grow to carry a real clipboard; here the
    // payload is bounded only by memory.
    let payload = "A".repeat(4096);
    let seq = format!("\x1b]52;c;{payload}\x1b\\");
    let s = parse(seq.as_bytes(), 80);
    assert_eq!(
        s.shared.clipboard.payload.as_deref().map(<[u8]>::len),
        Some(4096)
    );
}
