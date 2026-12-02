// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Fixture paths and the snapshot-suite driver.

use std::path::{Path, PathBuf};

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

use crate::dump::dump;
use crate::onlcr;

/// The workspace `assets/fixtures` root.
#[must_use]
pub fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fixtures")
}

/// A fixture directory: `assets/fixtures/{group}/{name}`.
#[must_use]
pub fn fixture_dir(group: &str, name: &str) -> PathBuf {
    fixtures_root().join(group).join(name)
}

/// Replay every `*.{ext}` fixture in `dir` through a fresh cell screen and
/// compare against the committed snapshots. Returns the diverging fixtures.
#[must_use]
pub fn snapshot_suite(
    dir: &Path,
    ext: &str,
    cols: usize,
    rows: usize,
    apply_onlcr: bool,
) -> Vec<String> {
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok();
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path().extension().is_some_and(|x| x == ext)
                && e.path().file_stem().is_some_and(|s| s != "protocol")
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no {ext} fixtures in {dir:?}");

    let mut failures = Vec::new();
    for name in &names {
        let path = dir.join(name);
        let mut bytes = std::fs::read(&path).unwrap();
        if apply_onlcr {
            bytes = onlcr(&bytes);
        }
        let mut screen = CellScreen::new(Grid::new(cols, 0));
        screen.set_rows(rows);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, &bytes);
        screen.flush();

        let got = dump(&screen, rows);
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
    failures
}
