// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays a captured bubbletea session.

use std::fmt::Write as _;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const COLS: usize = 80;
const ROWS: usize = 24;

/// Dump the visible viewport into a stable, diff-friendly string.
fn dump(screen: &CellScreen) -> String {
    let mut out = String::new();
    let lines = &screen.lines;
    let start = lines.len().saturating_sub(ROWS);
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
                if attrs.italic() {
                    note.push_str("I,");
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
fn bubbletea_session() {
    let path = jetfish_replay::fixture_dir("apps", "bubbletea").join("session.stdout");
    let bytes = std::fs::read(&path).unwrap();

    let mut screen = CellScreen::new(Grid::new(COLS, 0));
    screen.set_rows(ROWS);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, &bytes);
    screen.flush();

    let got = dump(&screen);
    let snapshot_path = jetfish_replay::fixture_dir("apps", "bubbletea").join("session.snapshot");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !snapshot_path.exists() {
        std::fs::write(&snapshot_path, &got).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&snapshot_path).unwrap();
    assert_eq!(
        got, expected,
        "bubbletea session snapshot diverged (run UPDATE_SNAPSHOTS=1)"
    );
}
