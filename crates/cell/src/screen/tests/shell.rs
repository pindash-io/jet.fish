// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shell integration: `OSC 133` prompt marks, `OSC 7` cwd, iTerm2 inline images, and
//! full-screen TUI frames.

use vtty::{ColorId, Parser};

use super::*;

#[test]
fn osc1337_places_iterm2_inline_image() {
    // Non-png payloads, jpeg/gif/raw are not decoded: no image is placed.
    let s = parse(b"\x1b]1337;File=inline=1:AAAA\x1b\\", 80);
    assert!(s.buf.image().is_none());

    // A 1×1 transparent png is decoded and placed at the cursor.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let seq = format!("\x1b]1337;File=name=hello.png;inline=1:{png}\x1b\\");
    let s = parse(seq.as_bytes(), 80);
    let img = s.buf.image().expect("iterm2 image placed");
    assert_eq!((img.size.x, img.size.y), (1, 1));
    assert_eq!(img.pixels.len(), 4);
}

#[test]
fn osc7_cwd_and_osc133_shell_marker() {
    let s = parse(b"\x1b]7;file://host/path\x1b\\", 80);
    assert_eq!(s.cwd(), Some("file://host/path"));
    let s = parse(b"\x1b]133;A\x1b\\", 80);
    assert_eq!(s.shell_marker(), Some(b'A'));
}

#[test]
fn osc133_parses_aid_and_exit_code() {
    // `OSC 133;D;<code>`, positional exit code and `aid=` prompt id.
    let s = parse(b"\x1b]133;D;3\x1b\\", 80);
    assert_eq!(s.shell_marker(), Some(b'D'));
    assert_eq!(s.shell_exit_code(), Some(3));
    assert_eq!(s.shell_aid(), None);

    let s = parse(b"\x1b]133;A;aid=abc123\x1b\\", 80);
    assert_eq!(s.shell_marker(), Some(b'A'));
    assert_eq!(s.shell_aid(), Some("abc123"));
    assert_eq!(s.shell_exit_code(), None);

    // iTerm2's `D;<code>;aid=<id>` carries a positional code and a key=value aid.
    let s = parse(b"\x1b]133;D;7;aid=xyz\x1b\\", 80);
    assert_eq!(s.shell_marker(), Some(b'D'));
    assert_eq!(s.shell_exit_code(), Some(7));
    assert_eq!(s.shell_aid(), Some("xyz"));

    // fish: `C;cmdline_url=<url-encoded command>` is URL-decoded.
    let s = parse(b"\x1b]133;C;cmdline_url=ls%20-la\x1b\\", 80);
    assert_eq!(s.shell_marker(), Some(b'C'));
    assert_eq!(s.shell_cmdline(), Some("ls -la"));
}

#[test]
fn starship_prompt_ed_sgr_and_wide_emoji() {
    // A realistic starship prompt: fish `ESC[J` (`ED`), bold+faint truecolor
    // directory emoji, bold 256-color package emoji, bold truecolor char.
    let s = parse(
        b"\x1b[J\
          \x1b[1;2;38;2;64;160;43m\xf0\x9f\x8c\x90\x1b[0m\
          \x1b[1;38;5;208m\xf0\x9f\x93\xa6\x1b[0m\
          \x1b[1;38;2;64;160;43m\xce\xbb\x1b[0m",
        80,
    );
    assert_eq!(s.line_text(0).trim_end(), "\u{1F310}\u{1F4E6}\u{03BB}");
    let cells = s.visible_cells_at(0);
    // ED0 first materializes the full 80-column row, then the prompt
    // overwrites the first five columns: three content cells plus the
    // trailing erased blanks follow.
    assert_eq!(cells.len(), 78);
    // `🌐`: wide emoji, bold + faint + truecolor green.
    assert_eq!((cells[0].ch(), cells[0].width()), ('\u{1F310}', 2));
    assert!(cells[0].attrs(&s.styles).bold() && cells[0].attrs(&s.styles).dim());
    assert_eq!(resolve(&s, cells[0].attrs(&s.styles).fg()), 0x40a02bff);
    // `📦`: wide emoji, bold + 256-color 208.
    assert_eq!((cells[1].ch(), cells[1].width()), ('\u{1F4E6}', 2));
    assert!(cells[1].attrs(&s.styles).bold());
    assert_eq!(cells[1].attrs(&s.styles).fg(), ColorId(208));
    // `λ`: width-1 prompt char, bold + truecolor green.
    assert_eq!((cells[2].ch(), cells[2].width()), ('\u{03BB}', 1));
    assert_eq!(resolve(&s, cells[2].attrs(&s.styles).fg()), 0x40a02bff);
}

#[test]
fn bubbletea_v2_frame_lifecycle() {
    // A representative bubbletea v2 frame: enter alt screen, set the full input-
    // mode surface, sync update, hide cursor, bracketed paste, mouse, kitty
    // keyboard, draw `SGR` content, then tear everything down.
    let mut s = screen(80, 24);
    let mut p = Parser::new();

    // Enter + draw, frame open
    p.advance(
        &mut s,
        b"\x1b[?1049h\
          \x1b[?2026h\x1b[?25l\
          \x1b[?2004h\
          \x1b[?1002h\x1b[?1006h\
          \x1b[>1u\
          \x1b[2;1H\x1b[1;38;5;208mhello\x1b[0m",
    );
    s.flush();
    // Alt screen content is at row 1, 0-based; 256-color bold orange.
    assert_eq!(s.line_text(1), "hello");
    let cells = s.visible_cells_at(1);
    let cell = &cells[0];
    assert_eq!(cell.attrs(&s.styles).fg(), ColorId(208));
    assert!(cell.attrs(&s.styles).bold());
    // Modes are on; sync update is open and the cursor is hidden.
    assert!(s.synchronized_output_active());
    assert!(!s.cursor_visible());
    assert!(s.bracketed_paste());
    assert_eq!(s.mouse_mode(), 1002);
    assert_eq!(s.keyboard_flags(), 1);

    // Close the frame
    send(&mut s, b"\x1b[?25h\x1b[?2026l");
    assert!(!s.synchronized_output_active());
    assert!(s.cursor_visible());

    // Exit + restore
    p.advance(
        &mut s,
        b"\x1b[>4m\x1b[<1u\
          \x1b[?2004l\x1b[?1002l\x1b[?1006l\
          \x1b[?1049l",
    );
    s.flush();
    assert!(!s.bracketed_paste());
    assert_eq!(s.mouse_mode(), 0);
    assert_eq!(s.keyboard_flags(), 0);
    // Main screen restored, the alt-screen "hello" is discarded.
    assert_eq!(s.line_text(0), "");
}

#[test]
fn focus_blur_preserves_footer_rows() {
    // pi's footer, cwd path + mode-usage lines must survive a focus blur:
    // `report_focus` must only emit the focus event, never mutate the grid.
    let mut s = CellScreen::new(Grid::new(80, 24));
    s.set_rows(24);
    let mut p = Parser::new();
    // pi's alt screen: enter alt + enable focus reporting, 1004.
    p.advance(&mut s, b"\x1b[?1049h\x1b[?1004h");
    // Draw the footer: cwd path on row 23, mode usage on row 24.
    p.advance(&mut s, b"\x1b[23;1H/path/to/cwd");
    send(&mut s, b"\x1b[24;1Hmode usage");

    let footer = || (s.line_text(22), s.line_text(23));
    let before = footer();

    // Blur: `CSI` O, footer rows untouched.
    assert_eq!(s.report_focus(false).as_deref(), Some(b"\x1b[O".as_slice()));
    assert_eq!(footer(), before, "blur must preserve the footer rows");

    // Refocus: `CSI` I, footer still untouched.
    assert_eq!(s.report_focus(true).as_deref(), Some(b"\x1b[I".as_slice()));
    assert_eq!(footer(), before, "refocus must preserve the footer rows");
}

#[test]
fn osc133_tracks_prompt_and_output_rows() {
    // `OSC 133` C/A rows let a caller cut the command output out of the
    // transcript.
    let mut screen = screen(20, 4);
    let mut p = Parser::new();
    // Prompt, then the shell marks output start, prints, and marks the prompt.
    p.advance(&mut screen, b"\x1b]133;A\x1b\\$ ");
    p.advance(&mut screen, b"\r\n\x1b]133;C\x1b\\hello\r\nworld\r\n");
    p.advance(&mut screen, b"\x1b]133;A\x1b\\$ ");
    screen.flush();
    assert_eq!(screen.prompt_start_row(), Some(3));
    assert_eq!(screen.output_start_row(), Some(1));
    assert_eq!(screen.command_output_text().as_deref(), Some("hello\nworld"));
}

#[test]
fn osc133_rows_survive_scrollback_trim() {
    // Markers whose row is trimmed away become `None`; rows still in the buffer
    // shift down by the dropped count.
    let mut screen = screen(20, 2);
    let mut p = Parser::new();
    // C marker at row 0, so it scrolls off, A marker at row 3, it shifts.
    p.advance(&mut screen, b"\x1b]133;C\x1b\\b\r\nc\r\nd\r\ne");
    p.advance(&mut screen, b"\x1b]133;A\x1b\\");
    screen.flush();
    assert_eq!(screen.output_start_row(), Some(0));
    assert_eq!(screen.prompt_start_row(), Some(3));
    let trimmed = screen.trim_scrollback(1);
    assert!(!trimmed.is_empty());
    assert_eq!(screen.output_start_row(), None, "output row scrolled off");
    assert_eq!(screen.prompt_start_row(), Some(2), "prompt row shifted by the drop");
}

#[test]
fn osc133_tracks_input_row_and_command_text() {
    // `OSC 133` B, input start: C, output start brackets the command the
    // user typed, completing the A/B/C row-level semantic set.
    let mut screen = screen(20, 4);
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b]133;A\x1b\\$ ");
    p.advance(&mut screen, b"\x1b]133;B\x1b\\echo hi");
    p.advance(&mut screen, b"\r\n\x1b]133;C\x1b\\hi\r\n");
    p.advance(&mut screen, b"\x1b]133;A\x1b\\$ ");
    screen.flush();
    assert_eq!(screen.input_start_row(), Some(0));
    assert_eq!(screen.command_text().as_deref(), Some("$ echo hi"));
}

#[test]
fn spinner_selection_copy_paste_roundtrip() {
    let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    for frame in frames {
        let mut s = screen(20, 2);
        // The pi loading line: spinner + message.
        send(&mut s, format!("{frame} Working").as_bytes());
        // Select just the spinner cell (0,0), copy it, selection_text + the window
        // shell's trim_copy, and paste it back.
        let text = s.selection_text(CellPoint { col: 0, line: 0 }, CellPoint { col: 0, line: 0 });
        let trimmed = {
            let mut lines: Vec<&str> = text.lines().collect();
            while lines.last().is_some_and(|l| l.trim().is_empty()) {
                lines.pop();
            }
            let mut out = String::new();
            for (i, line) in lines.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(line.trim_end_matches([' ', '\t']));
            }
            out
        };
        let bytes = jetfish_runtime::paste_bytes(&trimmed, false);
        assert_eq!(
            bytes,
            frame.to_string().as_bytes(),
            "{frame} must round-trip through select/copy/paste, got {bytes:02x?}"
        );
    }
}

#[test]
fn spinner_copy_is_isolated_from_the_neighbour_cursor() {
    let mut s = screen(20, 2);
    send(&mut s, "⠸ Working".as_bytes());
    let text = s.selection_text(CellPoint { col: 0, line: 0 }, CellPoint { col: 0, line: 0 });
    assert_eq!(text, "⠸", "spinner cell must copy exactly the frame");
}

/// `cat` of a file with no trailing newline: the shell, fish writes a dim
/// `⏎` marker on the output's last line, then the prompt on the next line.
/// The last `}` and the `⏎` must both stay on that line.
#[test]
fn cat_without_trailing_newline_keeps_brace_and_marker() {
    const JSON: &[u8] = include_bytes!("../../../tests/fixtures/cat_no_trailing_newline.json");
    let mut s = screen(80, 25);
    // A little history so the output lands mid-screen like a real session.
    send(&mut s, b"~\r\n> \r\ncat file.json\r\n");
    // The `cat` output: `\n` becomes `\r\n` on the PTY; the file has no
    // trailing newline, so the last byte is `}`.
    let mut cat = Vec::new();
    for &b in JSON {
        if b == b'\n' {
            cat.extend_from_slice(b"\r\n");
        } else {
            cat.push(b);
        }
    }
    send(&mut s, &cat);
    // The fish missing-newline marker + prompt, see `abandon_line_string`.
    let mut prompt = Vec::new();
    prompt.extend_from_slice(b"\x1b[?25h\x1b[2m\xe2\x8f\x8e\x1b[m");
    prompt.extend_from_slice(&[b' '; 79]);
    prompt.extend_from_slice(b"\r\xe2\x8f\x8e \r\x1b[K");
    send(&mut s, &prompt);

    // The output is `{`, the body, then `}⏎` + spaces on the last line.
    assert_eq!(s.line_text(3), "{");
    assert_eq!(s.line_text(4), "  \"key\": \"value\"");
    assert_eq!(
        s.line_text(5).trim_end(),
        "}\u{23CE}",
        "the closing brace and the missing-newline marker stay on the line"
    );
}

/// The shell's `OSC 133` A, prompt start collapses wrapped prompt rows, but
/// must not collapse a wrapped output tail: fish's missing-newline marker
/// fills the last output line and wraps, so the `}⏎` line is wrapped output,
/// not a prompt continuation.
#[test]
fn osc133a_keeps_a_wrapped_output_tail() {
    let mut s = screen(80, 25);
    send(&mut s, b"~\r\n> \r\ncat file.json\r\n");
    // The shell marks the command start before the output runs.
    send(&mut s, b"\x1b]133;C;cmdline_url=x\x1b\\");
    send(&mut s, b"{\r\n  \"key\": \"value\"\r\n}");
    // The missing-newline marker, fills the line and wraps.
    let mut marker = Vec::new();
    marker.extend_from_slice(b"\x1b[?25h\x1b[2m\xe2\x8f\x8e\x1b[m");
    marker.extend_from_slice(&[b' '; 79]);
    marker.extend_from_slice(b"\r\xe2\x8f\x8e \r\x1b[K");
    send(&mut s, &marker);
    assert_eq!(s.line_text(5).trim_end(), "}\u{23CE}");

    // The next prompt's `OSC 133` A + clear-below must not erase the wrapped
    // output tail.
    send(&mut s, b"\x1b]133;A;aid=x\x1b\\\x1b[J\r\n\x1b[K");
    assert_eq!(
        s.line_text(5).trim_end(),
        "}\u{23CE}",
        "OSC 133 A must not collapse the wrapped output tail"
    );
}

/// `LF` at the viewport bottom must append a line, scrollback growth, not
/// clamp the cursor or drop the top line.
#[test]
fn line_feed_at_bottom_appends_a_line() {
    let mut screen = CellScreen::new(Grid::new(48, 0));
    screen.set_rows(5);
    // Fill the last line to the right margin.
    let mut parser = vtty::Parser::new();
    for _ in 0..5 {
        parser.advance(&mut screen, b"123456789012345678901234567890123456789012345678");
    }
    screen.flush();
    let before = screen.line_count();
    let cursor = screen.cursor_row();

    // `LF` at the bottom: grows the buffer and moves to the new line.
    parser.advance(&mut screen, b"\n");
    screen.flush();
    assert_eq!(screen.line_count(), before + 1, "LF must append a line");
    assert_eq!(screen.cursor_row(), cursor + 1, "cursor moves down");
}
