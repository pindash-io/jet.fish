// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Snapshot regression tests.
//!
//! Replay each vt scenario and compare the drawn screen against a committed
//! reference snapshot.
//!
//! Regenerate with:
//!   `UPDATE_SNAPSHOTS=1` cargo test -p `jetfish_replay` --test snapshot

use std::path::{Path, PathBuf};

use jetfish_replay::{Chunk, draw, generate, replay};

fn snapshot_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(format!("{name}.snap"))
}

#[test]
fn scenarios_match_snapshots() {
    for (name, bytes) in generate::scenarios() {
        let screen = replay(&[Chunk::new(0, bytes.to_vec())], 80, 24);
        let got = draw(&screen);
        let path = snapshot_path(name);

        if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &got).unwrap();
            continue;
        }

        let expected = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("missing snapshot for `{name}`; run UPDATE_SNAPSHOTS=1"));
        assert_eq!(got, expected, "scenario `{name}` snapshot diverged");
    }
}
