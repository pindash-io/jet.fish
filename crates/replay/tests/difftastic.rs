// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured `difft --color always` output.

const COLS: usize = 160;
const ROWS: usize = 40;

#[test]
fn difftastic_output() {
    let failures = jetfish_replay::snapshot_suite(
        &jetfish_replay::fixture_dir("apps", "difftastic"),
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
