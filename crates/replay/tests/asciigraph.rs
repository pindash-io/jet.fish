// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured asciigraph output (box-drawing, 256-color SGR).

const COLS: usize = 80;
const ROWS: usize = 30;

#[test]
fn asciigraph_output() {
    let failures = jetfish_replay::snapshot_suite(
        &jetfish_replay::fixture_dir("apps", "asciigraph"),
        "stdout",
        COLS,
        ROWS,
        true,
    );
    assert!(
        failures.is_empty(),
        "{} fixture(s) diverged:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
