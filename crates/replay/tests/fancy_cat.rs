// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured fancy-cat image output.

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const COLS: usize = 40;
const ROWS: usize = 10;

fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(jetfish_replay::fixture_dir("apps", "fancy-cat"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "stdout"))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
    names.sort();
    names
}
#[test]
fn fancy_cat_image() {
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok();
    let names = fixture_names();
    assert!(!names.is_empty(), "no fancy_cat fixtures found");

    let mut failures = Vec::new();
    for name in &names {
        let path = jetfish_replay::fixture_dir("apps", "fancy-cat").join(name);
        let bytes = std::fs::read(&path).unwrap();

        let mut screen = CellScreen::new(Grid::new(COLS, 0));
        screen.set_rows(ROWS);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, &bytes);
        screen.flush();

        let got = jetfish_replay::dump_image(&screen, ROWS);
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
