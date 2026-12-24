// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured Tibetan, Kailasa prompts: the packed tsheg/fallback
//! glyph cell model and a reverse-video selection over the run.

const COLS: usize = 80;
const ROWS: usize = 5;

#[test]
fn tibetan_prompt_and_selection() {
    let failures = jetfish_replay::snapshot_suite(
        &jetfish_replay::langs_dir("tibetan"),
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
