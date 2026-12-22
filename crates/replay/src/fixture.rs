// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Fixture paths and the snapshot-suite driver.

use std::path::{Path, PathBuf};

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

use crate::dump::dump;
use crate::onlcr;

/// Returns the replays fixtures root, `crates/replay/tests/fixtures`.
#[must_use]
pub fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Returns the app session directory, `tests/fixtures/apps/{name}`.
#[must_use]
pub fn app_dir(name: &str) -> PathBuf {
    fixtures_root().join("apps").join(name)
}

/// Returns the conformance corpus directory,
/// `tests/fixtures/conformance/{name}`.
#[must_use]
pub fn conformance_dir(name: &str) -> PathBuf {
    fixtures_root().join("conformance").join(name)
}

/// Returns the language/codepoint rendering directory,
/// `tests/fixtures/langs/{name}`.
#[must_use]
pub fn langs_dir(name: &str) -> PathBuf {
    fixtures_root().join("langs").join(name)
}

/// Replays every `*.{ext}` fixture in `dir` through a fresh cell screen
/// and compares against the committed snapshots. Returns the diverging fixtures.
///
/// # Panics
///
/// Panics if `dir` cannot be listed.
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
        .expect("read fixture dir")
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
        let mut bytes = std::fs::read(&path).expect("read fixture");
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
            std::fs::write(&snapshot_path, &got).expect("write snapshot");
            continue;
        }
        let expected = std::fs::read_to_string(&snapshot_path).expect("read snapshot");
        if got != expected {
            failures.push(format!("{name}:\n--- expected ---\n{expected}--- got ---\n{got}"));
        }
    }
    failures
}
