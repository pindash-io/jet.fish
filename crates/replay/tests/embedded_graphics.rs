// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays the embedded-graphics-terminal demo.

const COLS: usize = 80;
const ROWS: usize = 30;

#[test]
fn embedded_graphics_output() {
    let failures = jetfish_replay::snapshot_suite(
        &jetfish_replay::fixture_dir("apps", "embedded-graphics-terminal"),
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
