// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays a captured bookokrat kitty/shm session.

use std::fmt::Write as _;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const COLS: usize = 40;
const ROWS: usize = 10;

fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(jetfish_replay::fixture_dir("apps", "bookokrat"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "stdout"))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
    names.sort();
    names
}

/// Dump the decoded image (if the protocol produced one) and the cell content.
fn dump(screen: &mut CellScreen) -> String {
    let mut out = String::new();
    if let Some(img) = screen.image() {
        let _ = writeln!(
            out,
            "{:?} {}x{} pixels={}",
            img.kind,
            img.size.x,
            img.size.y,
            img.pixels.len()
        );
    }
    // Host replies (e.g. the kitty `a=q` capability query → ok/enoent).
    if let Some(reply) = screen.take_pending_reply() {
        let _ = writeln!(out, "reply={:?}", reply);
    }
    let lines = &screen.lines;
    let start = lines.len().saturating_sub(ROWS);
    for (r, line) in lines.iter().skip(start).enumerate() {
        let text: String = line
            .visible_cells(&screen.text, screen.offset)
            .iter()
            .map(|c| c.ch())
            .collect();
        if !text.trim().is_empty() {
            let _ = writeln!(out, "r{r} {text:?}");
        }
    }
    out
}

#[test]
fn bookokrat_image() {
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok();
    let names = fixture_names();
    assert!(!names.is_empty(), "no bookokrat fixtures found");

    let mut failures = Vec::new();
    for name in &names {
        let path = jetfish_replay::fixture_dir("apps", "bookokrat").join(name);
        let bytes = std::fs::read(&path).unwrap();

        let mut screen = CellScreen::new(Grid::new(COLS, 0));
        screen.set_rows(ROWS);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, &bytes);
        screen.flush();

        let got = dump(&mut screen);
        let snapshot_path = path.with_extension("snapshot");
        if update || !snapshot_path.exists() {
            std::fs::write(&snapshot_path, &got).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&snapshot_path).unwrap();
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
