// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays alacritty's reference recordings.

use std::fmt::Write as _;
use std::path::Path;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(jetfish_replay::fixture_dir("conformance", "alacritty"))
            .unwrap()
            .filter_map(|e| e.ok())
            // Each recording is a directory (`recording`, `size.json`, `snapshot.txt`);
            // skip readme.md / license.
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
    names.sort();
    names
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// Dump the visible viewport (last `rows` lines) + cursor into a stable,
/// diff-friendly string. Cells with non-default attributes are annotated.
fn dump(screen: &CellScreen, rows: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "cursor {} {}",
        screen.cursor_row(),
        screen.cursor_col()
    );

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
            // Wide chars occupy `w` columns; the continuation reads as blank.
            // NUL blank placeholders read as spaces in the dump.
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
                note.pop(); // trailing comma
                notes.push(note);
            }
            col += w;
        }
        let _ = write!(out, "r{r} {:?}", text);
        if !notes.is_empty() {
            let _ = write!(out, "  [{}]", notes.join(" "));
        }
        out.push('\n');
    }
    out
}

#[test]
fn alacritty_recordings() {
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok();
    let names = fixture_names();
    assert!(!names.is_empty(), "no alacritty_ref fixtures found");

    let mut failures = Vec::new();
    for name in &names {
        let dir = jetfish_replay::fixture_dir("conformance", "alacritty").join(name);
        let recording = read(&dir.join("recording"));
        let size: serde_json::Value =
            serde_json::from_slice(&read(&dir.join("size.json"))).unwrap();
        let cols = usize::try_from(size["columns"].as_u64().unwrap()).unwrap();
        let rows = usize::try_from(size["screen_lines"].as_u64().unwrap()).unwrap();

        let mut screen = CellScreen::new(Grid::new(cols, 0));
        screen.set_rows(rows);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, &recording);
        screen.flush();

        let got = dump(&screen, rows);
        let snapshot_path = dir.join("snapshot.txt");
        if update || !snapshot_path.exists() {
            std::fs::write(&snapshot_path, &got).unwrap();
            continue;
        }
        let expected = String::from_utf8(read(&snapshot_path)).unwrap();
        if got != expected {
            failures.push(format!(
                "{name}:\n--- expected ---\n{expected}--- got ---\n{got}"
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} fixture(s) diverged:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
