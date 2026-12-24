// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured Thai, Thonburi prompts: the composed/decomposed sara-am
//! clusters, tone/vowel marks, and a reverse-video selection over the run.

const COLS: usize = 80;
const ROWS: usize = 5;

#[test]
fn thai_prompt_and_selection() {
    let failures = jetfish_replay::snapshot_suite(
        &jetfish_replay::langs_dir("thai"),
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
