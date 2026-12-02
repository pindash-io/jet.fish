// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays a captured zoxide session.

use std::fmt::Write as _;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

/// A small split pane.
///
/// Narrow and short, so fzf's 45% height clamps to nearly the full pane and
/// its partial overlay collides with the whole viewport.
const COLS: usize = 40;
const ROWS: usize = 8;

fn dump(screen: &CellScreen, rows: usize) -> String {
    let mut out = String::new();
    let lines = &screen.lines;
    let start = lines.len().saturating_sub(rows);
    for (r, line) in lines.iter().skip(start).enumerate() {
        let mut text = String::new();
        let mut notes = Vec::new();
        let mut col = 0_usize;
        let cells = line.visible_cells(&screen.text, screen.offset);
        for cell in &cells {
            let w = cell.width() as usize;
            let attrs = cell.attrs(screen.styles.slice());
            text.push(if cell.ch() == '\0' { ' ' } else { cell.ch() });
            for _ in 1..w {
                text.push(' ');
            }
            if w > 1 {
                notes.push(format!("{col}:w={w}"));
            }
            if attrs.fg() != vtty::DEFAULT_FG_ID
                || attrs.bg() != vtty::DEFAULT_BG_ID
                || attrs.bold()
                || attrs.italic()
                || attrs.underline()
                || attrs.inverse()
                || attrs.dim()
            {
                let mut note = format!("{col}:");
                if attrs.fg() != vtty::DEFAULT_FG_ID {
                    let _ = write!(note, "fg={:?},", attrs.fg());
                }
                if attrs.bg() != vtty::DEFAULT_BG_ID {
                    let _ = write!(note, "bg={:?},", attrs.bg());
                }
                if attrs.bold() {
                    note.push_str("B,");
                }
                if attrs.underline() {
                    note.push_str("U,");
                }
                if attrs.inverse() {
                    note.push_str("V,");
                }
                if attrs.dim() {
                    note.push_str("D,");
                }
                note.pop();
                notes.push(note);
            }
            col += w;
        }
        let _ = write!(out, "r{r} {text:?}");
        if !notes.is_empty() {
            let _ = write!(out, "  [{}]", notes.join(" "));
        }
        out.push('\n');
    }
    out
}

#[test]
fn zoxide_small_pane() {
    let path = jetfish_replay::fixture_dir("apps", "zoxide").join("session.stdout");
    let bytes = std::fs::read(&path).unwrap();
    let mut screen = CellScreen::new(Grid::new(COLS, 0));
    screen.set_rows(ROWS);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, &bytes);
    screen.flush();

    let got = dump(&screen, ROWS);
    let snapshot_path = jetfish_replay::fixture_dir("apps", "zoxide").join("session.snapshot");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !snapshot_path.exists() {
        std::fs::write(&snapshot_path, &got).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&snapshot_path).unwrap();
    assert_eq!(
        got, expected,
        "zoxide session snapshot diverged (run UPDATE_SNAPSHOTS=1)"
    );
}

/// The resize + TUI-exit repro.
///
/// A small pane grows before zi runs, then zi enters and exits. After exit
/// the prompt must stay top-anchored: the old window-layer y-shift pushed the
/// grid down by the sub-cell remainder. state that the window layer must draw
/// at `y_shift = 0`.
#[test]
fn zoxide_resize_then_exit_keeps_prompt_top_anchored() {
    let path = jetfish_replay::fixture_dir("apps", "zoxide").join("session.stdout");
    let zi = std::fs::read(&path).unwrap();

    // Small pane with a two-line fish prompt at the top (OSC 133 markers so
    // the resize takes the prompt-anchored reflow path).
    let mut screen = CellScreen::new(Grid::new(COLS, 0));
    screen.set_rows(ROWS);
    let mut parser = vtty::Parser::new();
    parser.advance(
        &mut screen,
        b"\x1b]133;A\x1b\\~\r\n\xe2\x9d\xaf \x1b]133;B\x1b\\",
    );

    // Zoom to a big pane before the TUI runs.
    screen.set_rows(28);

    // zi enters, draws, and exits.
    parser.advance(&mut screen, &zi);
    screen.flush();

    let got = dump(&screen, 28);
    let snapshot_path =
        jetfish_replay::fixture_dir("apps", "zoxide").join("resize.session.snapshot");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !snapshot_path.exists() {
        std::fs::write(&snapshot_path, &got).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&snapshot_path).unwrap();
    assert_eq!(
        got, expected,
        "zoxide resize session snapshot diverged (run UPDATE_SNAPSHOTS=1)"
    );
}
