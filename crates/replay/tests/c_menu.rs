// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured c-menu acs/SGR output.

const COLS: usize = 80;
const ROWS: usize = 30;

#[test]
fn c_menu_output() {
    let failures = jetfish_replay::snapshot_suite(
        &jetfish_replay::fixture_dir("apps", "c-menu"),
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
