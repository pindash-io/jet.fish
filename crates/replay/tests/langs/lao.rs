// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured Lao, Lao Sangam MN prompts: preposed/postposed vowels,
//! tone marks, and a reverse-video selection over the run.

const COLS: usize = 80;
const ROWS: usize = 5;

#[test]
fn lao_prompt_and_selection() {
    let failures = jetfish_replay::snapshot_suite(
        &jetfish_replay::langs_dir("lao"),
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
