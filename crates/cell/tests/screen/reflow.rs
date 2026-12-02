// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Reflow on resize.
//!
//! Padding rows, wide-grapheme overflow, and clamping.

use vtty::Parser;

use super::*;

#[test]
fn reflow_keeps_blank_padding_rows() {
    // A prompt on an EL/ED-erased viewport is followed by blank padding rows;
    // reflowing to a new width must keep them (Foot keeps the null slots).
    let mut s = screen(10, 5);
    send_all(&mut s, &[b"ab\r\ncd", b"\x1b[J"]);
    assert_eq!(s.lines.len(), 5);
    s.set_cols(8);
    assert_eq!(s.lines.len(), 5, "reflow must keep the blank padding rows");
    assert_eq!(s.line_text(0), "ab");
    assert_eq!(s.line_text(1).trim_end(), "cd");
    // The padding rows are empty, not materialized blanks.
    assert_eq!(s.line_text(2), "");
    assert_eq!(s.line_text(4), "");
}

#[test]
fn decawm_reset_wide_emoji_overflow_no_panic() {
    // DECAWM reset (?7l): a 2-cell emoji overflowing the last column is
    // dropped, not written overflowing, and never panics.
    let s = parse("\u{1b}[?7lA🌐".as_bytes(), 2);
    let text = s.line_text(0);
    assert_eq!(text.trim_end(), "A", "wide emoji dropped: {text:?}");
}

#[test]
fn reflow_on_resize() {
    // 10 chars at width 5 → two wrapped rows.
    let mut s = parse(b"abcdefghij", 5);
    assert_eq!(s.lines.len(), 2);
    assert_eq!(s.line_text(0), "abcde");
    assert_eq!(s.line_text(1), "fghij");
    assert!(s.lines[0].wrapped());
    assert!(!s.lines[1].wrapped());
    // Widen to 10 → the logical line re-joins into one row.
    s.set_cols(10);
    assert_eq!(s.lines.len(), 1);
    assert_eq!(s.line_text(0), "abcdefghij");
    assert!(!s.lines[0].wrapped());
    // Narrow back to 3 → re-splits into wrapped rows.
    s.set_cols(3);
    assert_eq!(
        s.lines
            .iter()
            .map(|l| l.text(&s.text, s.offset))
            .collect::<Vec<_>>(),
        vec!["abc", "def", "ghi", "j"]
    );
    assert!(s.lines[0].wrapped());
    assert!(s.lines[1].wrapped());
    assert!(s.lines[2].wrapped());
    assert!(!s.lines[3].wrapped());
}

#[test]
fn reflow_preserves_long_line_after_narrow_and_widen() {
    // A history line much longer than the viewport must survive a narrow +
    // widen resize (the "longest line was cleared" bug).
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"short line\r\n");
    let long = "L".repeat(200);
    p.advance(&mut s, long.as_bytes());
    send(&mut s, b"\r\nprompt");
    s.set_cols(20);
    s.set_cols(100);
    let joined: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
    assert!(
        joined.contains(&long),
        "long line lost after reflow: {joined:?}"
    );
}

#[test]
fn reflow_preserves_cell_colors() {
    // Resize reflow re-clusters the viewport lines; the rebuilt clusters must
    // intern their SGR attrs into the screen's StyleSet, not a local table
    // (the dropped-local-intern bug changed glyph colors on every resize).
    let mut s = screen(12, 4);
    send(&mut s, b"\x1b[31maaaa\x1b[34mbbbb\x1b[32mcccc");

    let colors = |s: &CellScreen| -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for line in &s.lines {
            let cells = line.visible_cells(&s.text, s.offset);
            for cell in &cells {
                let attrs = cell.attrs(&s.styles);
                out.push((s.resolve_fg(&attrs, 0, 0), s.resolve_bg(&attrs, 0, 0)));
            }
        }
        out
    };

    let before = colors(&s);
    s.set_cols(5); // reflow: re-split + re-cluster the long styled line
    let after = colors(&s);
    assert_eq!(before, after, "reflow must preserve resolved cell colors");
}

#[test]
fn reflow_widen_keeps_wrapped_history_line() {
    // The `target ->` symlink line (~140 cells) wraps at 80 cols. Narrowing
    // to 92 then widening to 95 must keep it ( lost it).
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    // Fill with the ls -la output so the target-> line is not the first row.
    for line in [
        "drwxr-xr-x@    - user 20 Oct 19:49 .git",
        ".rw-r--r--@  188 user  9 Oct 09:37 .gitignore",
        "drwxr-xr-x     - user 23 May 01:49 .jj",
        "drwxr-xr-x@    - user 15 May 19:13 .pi",
        ".rw-r--r--@  19k user 17 Oct 11:44 AGENTS.md",
        "drwxr-xr-x@    - user  6 Oct 14:08 assets",
        ".rw-r--r--@ 2.7k user  7 Jun 09:53 autoresearch.ideas.md",
        ".rw-r--r--@ 105k user  7 Jun 09:52 autoresearch.jsonl",
        ".rwxr-xr-x@  420 user  4 Jun 08:50 autoresearch.sh",
        ".rw-r--r--@ 149k user 20 Oct 18:40 Cargo.lock",
        ".rw-r--r--@ 6.1k user 20 Oct 18:40 Cargo.toml",
        "drwxr-xr-x@    - user 17 Oct 05:38 crates",
        "drwxr-xr-x     - user 20 Oct 18:40 docs",
        ".rw-r--r--@ 5.3k user 25 Sep 02:44 GPU_TEXT_RENDERING.md",
        "drwxr-xr-x@    - user  9 Oct 09:36 Jetfish.app",
        "drwxr-xr-x     - user 30 Sep 21:54 logs",
        ".rw-r--r--@   23 user  2 Jun 06:30 mise.toml",
        ".rw-r--r--@ 3.4k user 16 Oct 23:14 profile.json.gz",
        ".rw-r--r--@ 3.2k user  6 Oct 14:08 RESEARCH.md",
        ".rw-r--r--@  116 user 18 Oct 15:34 rustfmt.toml",
        "drwxr-xr-x@    - user 18 Oct 11:42 scripts",
    ] {
        p.advance(&mut s, line.as_bytes());
        p.advance(&mut s, b"\r\n");
    }
    let long = "lrwxr-xr-x@    - user  7 Oct 04:55 target -> /home/user/.cache/build/targets/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    p.advance(&mut s, long.as_bytes());
    p.advance(&mut s, b"\r\n");
    send(&mut s, b"\x1b]133;A\x1b\\prompt\r\n\x1b]133;B\x1b\\lambda ");
    s.set_cols(92);
    s.set_cols(95);
    let joined: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
    assert!(
        joined.contains("target ->"),
        "wrapped history line lost after 92->95 reflow: {joined}"
    );
}

#[test]
fn reflow_narrow_then_widen_preserves_content() {
    // A wide window narrowed to ~10 cols then widened again must preserve the
    // wrapped content (successive reflows reported `cells=250->10->…`).
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    for line in [
        "lrwxr-xr-x@    - user  7 Oct 04:55 target -> /home/user/.cache/build/targets/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "drwxr-xr-x@    - user 20 Oct 18:48 .git",
        "drwxr-xr-x     - user 23 May 01:49 .jj",
    ] {
        p.advance(&mut s, line.as_bytes());
        p.advance(&mut s, b"\r\n");
    }
    s.flush();

    let joined = |s: &CellScreen| -> String {
        s.lines
            .iter()
            .map(|l| l.text(&s.text, s.offset))
            .collect::<String>()
    };
    let before = joined(&s);

    // Narrow to 10 cols, then widen back out.
    s.set_cols(10);
    s.set_cols(12);
    s.set_cols(30);
    s.set_cols(80);

    let after = joined(&s);
    assert_eq!(
        before, after,
        "narrow+widen reflow must preserve the joined screen text"
    );
}

#[test]
fn reflow_narrow_keeps_last_output_lines() {
    // The capture lost the last ls output lines
    // (`scripts`, `target -> …`) once the viewport was reflowed to ~29 cols.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    for line in [
        "drwxr-xr-x@    - user 20 Oct 18:48 .git",
        ".rw-r--r--@  188 user  9 Oct 09:37 .gitignore",
        "drwxr-xr-x     - user 23 May 01:49 .svn",
        "drwxr-xr-x@    - user 15 May 19:13 .config",
        ".rw-r--r--@  19k user 17 Oct 11:44 README.md",
        "drwxr-xr-x@    - user  6 Oct 14:08 assets",
        ".rw-r--r--@ 2.7k user  7 Jun 09:53 notes.txt",
        ".rw-r--r--@ 105k user  7 Jun 09:52 data.json",
        ".rwxr-xr-x@  420 user  4 Jun 08:50 build.sh",
        ".rw-r--r--@ 149k user 20 Oct 18:40 Cargo.lock",
        ".rw-r--r--@ 6.1k user 20 Oct 18:40 Cargo.toml",
        "drwxr-xr-x@    - user 17 Oct 05:38 src",
        "drwxr-xr-x     - user 20 Oct 18:40 docs",
        ".rw-r--r--@ 5.3k user 25 Sep 02:44 DESIGN.md",
        "drwxr-xr-x@    - user  9 Oct 09:36 app",
        "drwxr-xr-x     - user 30 Sep 21:54 logs",
        ".rw-r--r--@   23 user  2 Jun 06:30 config.toml",
        ".rw-r--r--@ 3.4k user 16 Oct 23:14 profile.json.gz",
        ".rw-r--r--@ 3.2k user  6 Oct 14:08 CHANGELOG.md",
        ".rw-r--r--@  116 user 18 Oct 15:34 rustfmt.toml",
        "drwxr-xr-x@    - user 18 Oct 11:42 scripts",
        "lrwxr-xr-x@    - user  7 Oct 04:55 target -> /home/user/.cache/build/targets/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    ] {
        p.advance(&mut s, line.as_bytes());
        p.advance(&mut s, b"\r\n");
    }
    s.flush();

    s.set_cols(29);
    let joined: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
    for needle in ["scripts", "target ->", "CHANGELOG.md", "rustfmt.toml"] {
        assert!(
            joined.contains(needle),
            "reflow must keep {needle:?} (joined len {})",
            joined.len()
        );
    }
}

#[test]
fn resize_clips_prompt_first_line() {
    // The starship prompt's first line (the cwd) clips at the right edge
    // instead of wrapping: a too-long cwd must be cut, never pushed down.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]133;A\x1b\\");
    p.advance(
        &mut s,
        b"jetfish on HEAD (60c45d5) [!] is a very long starship prompt",
    );
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;B\x1b\\");
    send(&mut s, "λ ".as_bytes());

    let cursor_before = s.cursor_row();
    s.set_cols(20); // narrow: the prompt's first line clips, not wraps

    // The prompt's first line stays a single line, so the prompt's second
    // line and the cursor keep their row.
    let cursor = s.cursor_row();
    assert_eq!(cursor, cursor_before, "prompt must stay single-line");
    let top = cursor.saturating_sub(1);
    assert!(
        top == 0 || !s.lines[top - 1].wrapped(),
        "prompt's first line must not wrap"
    );
    // The clip keeps the prompt's head (the left part).
    assert!(
        s.line_text(top).contains("jetfish on HEAD"),
        "prompt head lost: {}",
        s.line_text(top)
    );
}

#[test]
fn prompt_first_line_clips_on_print() {
    // A too-long cwd printed onto the OSC 133 prompt's first line clips at
    // the right edge (no autowrap), so the prompt's second line and the
    // cursor stay put: the `autowrap_at` gate, independent of the reflow.
    let mut s = screen(20, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]133;A\x1b\\");
    p.advance(&mut s, b"a very long cwd that exceeds the 20-col grid");
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;B\x1b\\");
    send(&mut s, "λ ".as_bytes());

    // The cursor stays on the second prompt line (the `\r\n` landed on row 1).
    assert_eq!(
        s.cursor_row(),
        1,
        "cursor must stay on the prompt's second line"
    );
    assert!(!s.lines[0].wrapped(), "prompt's first line must not wrap");
    assert_eq!(
        s.line_text(0),
        "a very long cwd that",
        "prompt's first line must clip at the right edge"
    );
}

#[test]
fn fish_prompt_title_clips_on_print() {
    // The fish prompt emits `\r\n` between OSC 133 A and the starship title,
    // so the title prints one row below the marker; it must still clip.
    let mut s = screen(40, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]133;A\x1b\\\x1b[J\r\n\x1b[K");
    p.advance(&mut s, b"a very long cwd that exceeds the 40-col grid");
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;B\x1b\\");
    send(&mut s, "❯ ".as_bytes());

    assert_eq!(
        s.cursor_row(),
        2,
        "cursor must stay on the prompt's input line"
    );
    assert!(!s.lines[1].wrapped(), "prompt title must not wrap");
    assert_eq!(
        s.line_text(1),
        "a very long cwd that exceeds the 40-col ",
        "prompt title must clip at the right edge"
    );
}

#[test]
fn fish_prompt_title_clips_on_resize() {
    // The fish prompt's title row (one below the OSC 133 A marker) must also
    // clip on a width shrink: re-wrapping it would push the `❯` line and the
    // cursor down (the title jitter).
    let mut s = screen(40, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]133;A\x1b\\\x1b[J\r\n\x1b[K");
    p.advance(&mut s, b"a very long cwd that exceeds the 40-col grid");
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;B\x1b\\");
    send(&mut s, "❯ ".as_bytes());
    assert_eq!(
        s.cursor_row(),
        2,
        "cursor must stay on the prompt's input line"
    );

    s.set_cols(20); // narrow: the title must clip, not wrap

    assert_eq!(
        s.cursor_row(),
        2,
        "the title must not wrap and shift the cursor"
    );
    assert!(!s.lines[1].wrapped(), "the title row must not wrap");
    assert_eq!(
        s.line_text(1),
        "a very long cwd that exceeds the 40-col ",
        "the title must stay clipped at its old width"
    );
}

#[test]
fn cuu_reaches_prompt_in_scrollback() {
    // After an extreme shrink (1 row), the prompt sits in scrollback one row
    // above the cursor. The shell's relative `CSI A` redraw must still reach
    // it, otherwise the redraw lands one row low and duplicates the prompt
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    for i in 0..23 {
        p.advance(&mut s, format!("line {i}\r\n").as_bytes());
    }
    p.advance(
        &mut s,
        b"\x1b]133;A\x1b\\jetfish on HEAD (60c45d5)\r\n\x1b]133;B\x1b\\",
    );
    send(&mut s, "λ ".as_bytes());

    s.set_rows(1); // extreme shrink: the prompt moves above the viewport
    let cursor_before = s.cursor_row(); // the λ line, now the viewport top
    // The shell's 1-row redraw starts with `CSI A` (up 1). It must move up
    // into the scrollback to the prompt row, not clamp at the viewport top.
    send(&mut s, b"\x1b[A");
    assert_eq!(
        s.cursor_row(),
        cursor_before.saturating_sub(1),
        "CSI A must reach the prompt row in scrollback"
    );
}

#[test]
fn shrink_bottom_anchors_with_history() {
    // After output, the prompt has history above it. A height shrink must
    // keep the content glued to the buffer bottom (blanks above), not float
    // the prompt with blank rows beneath it ( jitter).
    let mut s = screen(80, 30);
    let mut p = Parser::new();
    for i in 0..23 {
        p.advance(&mut s, format!("line {i}\r\n").as_bytes());
    }
    p.advance(
        &mut s,
        b"\x1b]133;A\x1b\\jetfish on HEAD (60c45d5)\r\n\x1b]133;B\x1b\\",
    );
    send(&mut s, "λ ".as_bytes());
    // Grow (bottom-anchors, blanks above), then shrink back.
    s.set_rows(45);
    s.set_rows(25);
    s.flush();
    assert_eq!(
        s.cursor_row(),
        s.lines.len() - 1,
        "cursor must stay at the buffer bottom (no jitter)"
    );
    let flat: String = s
        .lines
        .iter()
        .map(|l| l.text(&s.text, s.offset))
        .collect::<Vec<_>>()
        .join("");
    assert_eq!(flat.matches("jetfish").count(), 1, "prompt duplicated");
}

#[test]
fn grow_shorter_than_viewport_stays_top_anchored() {
    // When the content is shorter than the viewport (`lines < rows`), a grow
    // must not shift the prompt to the bottom: the blank rows stay below the
    // content.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    for i in 0..23 {
        p.advance(&mut s, format!("line {i}\r\n").as_bytes());
    }
    p.advance(
        &mut s,
        b"\x1b]133;A\x1b\\jetfish on HEAD (60c45d5)\r\n\x1b]133;B\x1b\\",
    );
    send(&mut s, "λ ".as_bytes());
    let cursor_before = s.cursor_row(); // the λ line (25 content lines, cursor at 24)
    s.set_rows(45); // grow well past the content
    s.flush();
    assert_eq!(
        s.cursor_row(),
        cursor_before,
        "content shorter than viewport must not shift to the bottom"
    );
    // The prompt text must survive (not duplicated / dropped).
    let flat: String = s
        .lines
        .iter()
        .map(|l| l.text(&s.text, s.offset))
        .collect::<Vec<_>>()
        .join("");
    assert_eq!(flat.matches("jetfish").count(), 1);
}

#[test]
fn grow_after_reflow_with_cursor_at_bottom_stays_top_anchored() {
    // After a width reflow re-anchors the cursor to the bottom, a height grow
    // leaving content shorter than the new viewport must not rotate the cursor
    // down (the blank rows stay below the content).
    let mut s = screen(80, 10);
    let mut p = Parser::new();
    for i in 0..8 {
        p.advance(&mut s, format!("line {i} {}", "x".repeat(60)).as_bytes());
        p.advance(&mut s, b"\r\n");
    }
    p.advance(&mut s, b"\x1b]133;A\x1b\\");
    p.advance(&mut s, b"jetfish\r\n\x1b]133;B\x1b\\");
    send(&mut s, "λ ".as_bytes());
    // Width reflow: re-wraps the long lines, re-anchors the cursor to the
    // bottom, and sets PROMPT_REFLOWED.
    s.set_cols(40);
    s.flush();
    let reflowed_lines = s.lines.len();
    let cursor_after_reflow = s.cursor_row();
    assert_eq!(
        cursor_after_reflow,
        reflowed_lines - 1,
        "reflow bottoms the cursor"
    );
    // Height grow: content now fits (shorter than viewport) → stay top.
    s.set_rows(30);
    s.flush();
    assert_eq!(
        s.cursor_row(),
        cursor_after_reflow,
        "grow must not rotate the cursor to the bottom when content < viewport"
    );
    assert!(
        s.cursor_row() < s.lines.len() - 1,
        "blank rows must stay below the content (cursor {} of {})",
        s.cursor_row(),
        s.lines.len(),
    );
}

#[test]
fn grow_after_reflow_with_short_prompt_stays_top_anchored() {
    // A short (2-line) prompt has blank padding below it: a width reflow +
    // height grow must keep it top-anchored (blank rows stay below).
    let mut s = screen(80, 25);
    send_all(
        &mut s,
        &[
            b"\x1b]133;A\x1b\\jetfish\r\n\x1b]133;B\x1b\\",
            "ls ".as_bytes(),
        ],
    );
    assert_eq!(s.cursor_row(), 1, "prompt + input on rows 0 and 1");
    // Width reflow (sets PROMPT_REFLOWED), then a height grow.
    s.set_cols(40);
    s.flush();
    let cursor_after_reflow = s.cursor_row();
    s.set_rows(30);
    s.flush();
    assert_eq!(
        s.cursor_row(),
        cursor_after_reflow,
        "short prompt must stay top-anchored after reflow + grow"
    );
    assert!(
        s.cursor_row() < s.lines.len() - 1,
        "blank rows must stay below the content (cursor {} of {})",
        s.cursor_row(),
        s.lines.len(),
    );
}

#[test]
fn shrink_with_cursor_at_bottom_keeps_prompt() {
    // After `ls` output + prompt, the cursor sits at the bottom. Shrinking
    // rows must not drop the prompt/λ (the top rows become scrollback).
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    for line in [
        "drwxr-xr-x@    - user 20 Oct 23:15 .git",
        ".rw-r--r--@  188 user  9 Oct 09:37 .gitignore",
        "lrwxr-xr-x@    - user  7 Oct 04:55 target -> /home/user/.cache/build/targets/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    ] {
        p.advance(&mut s, line.as_bytes());
        p.advance(&mut s, b"\r\n");
    }
    p.advance(&mut s, b"\x1b]133;A\x1b\\");
    p.advance(
        &mut s,
        b"jetfish on HEAD (60c45d5) [!?] is \xf0\x9f\x93\xa6 v0.0.17",
    );
    p.advance(&mut s, b"\r\n\x1b]133;B\x1b\\");
    send(&mut s, "λ ".as_bytes());

    s.set_rows(25); // same rows: no-op for the shrink path
    let flat = |s: &CellScreen| -> String {
        s.lines
            .iter()
            .map(|l| l.text(&s.text, s.offset))
            .collect::<Vec<_>>()
            .join("")
    };
    let before = flat(&s);
    s.set_rows(20); // shrink with the cursor at the bottom
    let after = flat(&s);
    assert!(
        after.contains("jetfish on HEAD") && after.contains('λ'),
        "prompt must survive the shrink: {after}"
    );
    assert_eq!(
        after.matches("jetfish").count(),
        1,
        "prompt must not duplicate: {after}"
    );
    assert!(before.contains("0123456789abcdef"));
}

#[test]
fn reflow_preserves_wrapped_history_and_prompt() {
    // A wrapped history line and a wrapped prompt must both survive a narrow
    // → widen → narrow width sweep without duplication.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    let long_history = "lrwxr-xr-x@ - user target -> /home/user/.cache/build/targets/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    p.advance(&mut s, long_history.as_bytes());
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;A\x1b\\");
    p.advance(
        &mut s,
        b"jetfish on HEAD (60c45d5) [!] is a very long starship prompt with lots of text",
    );
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;B\x1b\\");
    send(&mut s, "λ ".as_bytes());

    let tail = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let prompt_head = "jetfish on HEAD";
    let flat = |s: &CellScreen| -> String {
        s.lines
            .iter()
            .map(|l| l.text(&s.text, s.offset))
            .collect::<Vec<_>>()
            .join("")
    };

    for cols in [60, 40, 20, 40, 60, 80] {
        s.set_cols(cols);
        // Simulate the shell's relative redraw (up 1 + erase + OSC 133 A).
        p.advance(&mut s, b"\x1b[A\x1b[K\x1b]133;A\x1b\\\x1b[J");
        p.advance(
            &mut s,
            b"jetfish on HEAD (60c45d5) [!] is a very long starship prompt with lots of text",
        );
        p.advance(&mut s, b"\r\n\x1b]133;B\x1b\\");
        p.advance(&mut s, "λ ".as_bytes());
        send(&mut s, b"\x1b[J\r\x1b[2C");
        let f = flat(&s);
        assert!(
            f.contains(tail),
            "cols={cols}: wrapped history tail lost: {f}"
        );
        assert!(
            f.contains(prompt_head),
            "cols={cols}: prompt head lost: {f}"
        );
        assert_eq!(
            f.matches("jetfish").count(),
            1,
            "cols={cols}: prompt duplicated"
        );
        assert_eq!(f.matches('λ').count(), 1, "cols={cols}: lambda duplicated");
    }
}

#[test]
fn resize_does_not_blank_single_line_prompt() {
    // A single-line prompt redraws via the shell's own `CSI A` + erase-below,
    // so `clear_prompt_for_redraw` must leave it alone (blanking it flickered).
    let mut s = screen(80, 25);
    send_all(
        &mut s,
        &[
            b"\x1b]133;A\x1b\\",
            b"short prompt",
            b"\r\n",
            b"\x1b]133;B\x1b\\",
            "λ ".as_bytes(),
        ],
    );

    s.set_cols(70); // still a single line

    let cursor = s.cursor_row();
    assert_eq!(
        s.line_text(cursor - 1).trim_end(),
        "short prompt",
        "single-line prompt must survive the resize"
    );
}

#[test]
fn prompt_redraw_overshoot_does_not_clear_history() {
    // Fish's relative prompt redraw can overshoot one row into the command
    // history during a rapid resize; the erase-line + erase-below must not
    // clear the history line above the prompt.
    let mut s = screen(20, 5);
    send_all(&mut s, &[b"history line\r\n", b"\x1b]133;A\x1b\\prompt"]);
    assert_eq!(s.prompt_start_row(), Some(1));
    // Overshoot: cursor up into the history line, then the prompt redraw's
    // `\x1b[K` (erase line) + `\x1b[J` (erase below).
    send(&mut s, b"\x1b[A\x1b[K\x1b[J");
    assert_eq!(
        s.line_text(0).trim_end(),
        "history line",
        "history preserved: {:?}",
        s.lines
            .iter()
            .map(|l| l.text(&s.text, s.offset))
            .collect::<Vec<_>>()
    );
}

#[test]
fn erase_below_blanks_viewport_rows_above_the_prompt() {
    // A main-screen TUI (fzf/zi) draws its box above the prompt/input line.
    // ED-0 from the box must blank the viewport rows below the cursor, not
    // skip them up to the prompt (the old prompt_row guard left stale glyphs).
    let mut s = screen(20, 5);
    send_all(
        &mut s,
        &[b"box1\r\nbox2\r\nbox3\r\n", b"\x1b]133;A\x1b\\", b"input"],
    );
    assert_eq!(s.prompt_start_row(), Some(3));
    // Home to the box top and erase to the end of the display.
    send(&mut s, b"\x1b[H\x1b[J");
    assert_eq!(
        s.line_text(0).trim_end(),
        "box1",
        "cursor line keeps its text (the prompt guard still applies)"
    );
    assert_eq!(s.line_text(1).trim_end(), "", "box row 1 must blank");
    assert_eq!(s.line_text(2).trim_end(), "", "box row 2 must blank");
    assert_eq!(s.line_text(3).trim_end(), "", "input line must blank");
}

#[test]
fn long_line_wraps_then_narrow_reflow_preserves_cells() {
    // Write a line longer than the grid (it autowraps), then narrow the grid
    // so it wraps into more rows: every cell must survive the re-split.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    let long = "L".repeat(200);
    p.advance(&mut s, long.as_bytes());
    send(&mut s, b"\r\n");
    s.set_cols(20);
    let joined: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
    let l_count = joined.chars().filter(|&c| c == 'L').count();
    assert_eq!(l_count, 200, "narrow reflow lost cells: {l_count}/200");
}

#[test]
fn reflow_preserves_cursor_on_wrapped_row() {
    // 10 chars at width 5 → [abcde (wrapped), fghij]; cursor after "j".
    let mut s = parse(b"abcdefghij", 5);
    assert_eq!(
        (s.cursor.x, s.cursor.y),
        (4, 1),
        "wrap_pending clamps to col 4"
    );
    assert!(s.scratch.contains(Flags::WRAP_PENDING));
    // Widen to 10 → one row; the cursor is at the right edge (col 9), one
    // cell past "j", with wrap still pending.
    s.set_cols(10);
    assert_eq!((s.cursor.x, s.cursor.y), (9, 0));
    assert!(
        s.scratch.contains(Flags::WRAP_PENDING),
        "still one-past the edge"
    );
    // Narrow to 3 → [abc, def, ghi, j], cursor just past "j".
    s.set_cols(3);
    assert_eq!((s.cursor.x, s.cursor.y), (1, 3));
    assert!(!s.scratch.contains(Flags::WRAP_PENDING));
}

#[test]
fn resize_resets_horizontal_margins() {
    // Reset the whole scroll region on resize, including the
    // DECSLRM horizontal margins. Without it, the stale `margin.y` from
    // the old width leaks into ICH/DCH/autowrap/cr and the lf/ri gate.
    let mut screen = screen(10, 2);
    screen.set_cols(20); // margin.y must reset to 19, not stay 9
    assert_eq!(screen.right_margin(), 19, "margin resets to the new width");
    let mut p = Parser::new();
    p.advance(&mut screen, b"\x1b[?1049h"); // alt, fixed 2-row grid
    p.advance(&mut screen, b"aaa\r\nbbb");
    // Bottom row, column 15: past the old width (10).
    p.advance(&mut screen, b"\x1b[2;16H\n");
    screen.flush();
    assert_eq!(screen.line_text(0).trim_end(), "bbb", "full-width scroll");
    assert_eq!(
        screen.cursor_col(),
        15,
        "column preserved through the scroll"
    );
}

#[test]
fn set_cols_alt_clamps_cursor_to_new_width() {
    // The alt screen is a fixed grid; a width shrink must clamp the cursor
    // so output arriving before the TUI redraws can't land out of bounds.
    let mut s = screen(80, 24);
    s.set_cols_alt(80);
    s.cursor.x = 79;
    s.set_cols_alt(50);
    assert_eq!(s.cursor.x, 49, "cursor clamps into the new width");
}

#[test]
fn set_cols_alt_does_not_wrap_rows() {
    // A MAIN-screen sync TUI (fzf/zi) keeps its rows intact on a width shrink:
    // `set_cols_alt` clips, never re-wraps.
    let mut s = screen(80, 24);
    let mut p = Parser::new();
    // One long row the TUI placed explicitly (no autowrap), then a second.
    let long = "X".repeat(90);
    p.advance(&mut s, long.as_bytes());
    p.advance(&mut s, b"\x1b[1B"); // explicit cursor down, NOT a wrap
    p.advance(&mut s, b"prompt");
    let before = s.lines.len();
    s.set_cols_alt(40);
    assert_eq!(s.lines.len(), before, "set_cols_alt must not wrap rows");
    // The plain reflow path does re-wrap the same content.
    let mut r = screen(80, 24);
    let mut p2 = Parser::new();
    p2.advance(&mut r, long.as_bytes());
    p2.advance(&mut r, b"\x1b[1B");
    p2.advance(&mut r, b"prompt");
    r.set_cols(40);
    assert!(r.lines.len() > before, "set_cols re-wraps the long row");
}

#[test]
fn set_rows_clip_does_not_drop_rows() {
    // A MAIN-screen sync TUI keeps its blank bottom margin on a height shrink:
    // `set_rows_clip` never drops the blank rows below the cursor.
    let mut s = screen(80, 24);
    let mut p = Parser::new();
    p.advance(&mut s, b"history\r\n");
    p.advance(&mut s, b"query"); // cursor at row 1, blank rows below
    let before = s.lines.len();
    s.set_rows_clip(3);
    assert_eq!(
        s.lines.len(),
        before,
        "set_rows_clip must not drop the blank rows below the cursor"
    );
    // The shell path does drop the blank padding below the cursor.
    let mut r = screen(80, 24);
    let mut p2 = Parser::new();
    p2.advance(&mut r, b"history\r\n");
    p2.advance(&mut r, b"query");
    let before2 = r.lines.len();
    r.set_rows(3);
    assert!(r.lines.len() < before2, "set_rows drops the blank padding");
}

#[test]
fn set_rows_keeps_csi_j_blanked_rows() {
    // A row blanked by a TUI's `CSI J` erase still carries `width` space
    // cells, so `set_rows` must not drop it (the fzf "history dropped" bug).
    // Only genuinely empty rows (`len == 0`) drop.
    let mut s = screen(80, 24);
    let mut p = Parser::new();
    p.advance(&mut s, b"history\r\n");
    p.advance(&mut s, b"query"); // cursor at row 1
    // `CSI J` (ED 0) blanks the rows below the cursor with the current pen.
    p.advance(&mut s, b"\x1b[1B"); // cursor to row 2
    p.advance(&mut s, b"\x1b[J");
    let before = s.lines.len();
    s.set_rows(2);
    assert_eq!(
        s.lines.len(),
        before,
        "CSI-J-blanked rows must survive the shrink"
    );
    // The same content without the `CSI J` blank drops the prefilled empty
    // rows (the ordinary shell path).
    let mut r = screen(80, 24);
    let mut p2 = Parser::new();
    p2.advance(&mut r, b"history\r\n");
    p2.advance(&mut r, b"query");
    r.set_rows(2);
    assert_eq!(r.lines.len(), 2, "prefilled empty rows must drop");
}

#[test]
fn set_cols_clip_rewraps_scrollback_not_viewport() {
    // A width shrink via `set_cols_clip` (the sync-TUI path) re-wraps the
    // scrollback (the shell history) but clips the viewport (the TUI's live
    // overlay rows stay put).
    let mut s = screen(80, 3);
    let mut p = Parser::new();
    let long = "L".repeat(500);
    p.advance(&mut s, long.as_bytes()); // wraps past the 3-row viewport → scrollback
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"query"); // the viewport's last row
    let before = s.lines.len();
    assert!(before > 3, "the long line created a scrollback");
    s.set_cols_clip(30);
    assert!(
        s.lines.len() > before,
        "the long scrollback line must re-wrap: {before} -> {}",
        s.lines.len()
    );
    let all: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
    assert!(all.contains('L'), "the long line survives the re-wrap");
    assert!(all.contains("query"), "the viewport row survives the clip");
}

#[test]
fn reflow_reanchors_prompt_marker() {
    // prompt (OSC 133 A marks prompt_start_row=0), then `ls` output, then the
    // resize reflow must keep prompt_start_row on the prompt's new visual row.
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]133;A\x1b\\prompt\r\n");
    for i in 0..10 {
        // 75 chars: fits at 80, wraps at 70 (the reflow then moves the prompt).
        p.advance(
            &mut s,
            format!("file{i}.txt {}\r\n", "x".repeat(66)).as_bytes(),
        );
    }
    // The shell re-prints the prompt at the bottom (OSC 133 A updates the row).
    send(&mut s, b"\x1b]133;A\x1b\\prompt\r\n\x1b]133;B\x1b\\lambda ");
    let before = s.prompt_start_row().unwrap();
    s.set_cols(70); // reflow narrows -> more wrapped rows
    let after = s.prompt_start_row().unwrap();
    assert!(
        after > before,
        "prompt marker must move down through the reflow (was {before}, now {after})"
    );
    assert!(after < s.lines.len(), "prompt marker must stay in bounds");
}

#[test]
fn reflow_keeps_prompt_in_scrollback() {
    // A prompt scrolled above the viewport must keep its absolute row through
    // a width reflow (the old `saturating_sub` underflow re-anchored it and
    // the shell's `\x1b[J` cleared the output above: "history cleared").
    let mut s = screen(80, 25);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]133;A\x1b\\$ "); // prompt at line 0
    for i in 0..60 {
        p.advance(&mut s, format!("out {i}\r\n").as_bytes());
    }
    s.flush();
    assert_eq!(s.prompt_start_row(), Some(0));
    assert!(s.lines.len() > 25, "prompt is in the scrollback");
    s.set_cols(60); // width reflow
    assert_eq!(
        s.prompt_start_row(),
        Some(0),
        "the prompt row must not be re-anchored to the viewport start"
    );
}

#[test]
fn selection_anchor_round_trips_across_width_reflow() {
    // "abcdefghijklmnop" wraps at width 10 into ["abcdefghij", "klmnop"].
    let mut s = parse(b"abcdefghijklmnop", 10);
    // 'k' sits on the continuation row (1), column 0.
    let logical_line = s.logical_line_index(1);
    let byte = s.byte_offset_at_col(1, 0);
    assert_eq!(
        logical_line, 0,
        "the continuation row shares logical line 0"
    );
    assert_eq!(byte, 10, "'k' is the 10th byte of the logical line");

    // Width reflow to 8: ["abcdefgh", "ijklmnop"].
    s.set_cols(8);

    let start = s.physical_row_for_logical(logical_line);
    let (row, col) = s.col_at_byte_offset(start, byte);
    assert_eq!((row, col), (1, 2), "'k' moves to row 1, column 2");
    let text = s.line_text(row);
    assert_eq!(
        text.chars().nth(col),
        Some('k'),
        "the re-anchored selection still points at the same text"
    );
}

#[test]
fn streaming_set_cols_rewraps_the_viewport() {
    // A pager (less / git diff) streams below the prompt: a width shrink must
    // re-wrap the whole buffer: clipping the viewport to the old width
    // truncates the diff until the pager redraws.
    let mut s = screen(80, 3);
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]133;A\x1b\\$ "); // prompt at line 0 (clips)
    p.advance(&mut s, b"\r\n\r\n"); // move below the prompt's clipping rows (0 and 1)
    p.advance(&mut s, "x".repeat(400).as_bytes()); // soft-wraps from line 2
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"query"); // the viewport's live row (cursor below prompt)
    s.flush();
    assert!(s.cursor_row() > 2, "the long line streams below the prompt");

    s.set_cols(40);
    let all: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
    assert_eq!(
        all.matches('$').count(),
        1,
        "the prompt survives the reflow"
    );
    assert_eq!(
        all.matches('x').count(),
        400,
        "the wrapped line must re-wrap, not clip"
    );
    assert!(
        all.contains("query"),
        "the viewport row must survive the reflow"
    );
}
