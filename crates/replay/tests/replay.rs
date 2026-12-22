// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Deterministic replay of the synthetic scenarios.

use jetfish_replay::{Chunk, draw, generate, replay};

#[test]
fn replay_and_draw_are_deterministic() {
    let chunks = vec![Chunk::new(0, b"ab\r\ncd".to_vec()), Chunk::new(1, b"\x1b[1;1H".to_vec())];
    let a = replay(&chunks, 80, 24);
    let b = replay(&chunks, 80, 24);
    assert_eq!(draw(&a), draw(&b), "replay must be deterministic");
}

#[test]
fn gen_scenarios_parse_cleanly() {
    for (name, bytes) in generate::scenarios() {
        let chunks = vec![Chunk::new(0, bytes.to_vec())];
        let screen = replay(&chunks, 80, 24);
        assert!(!draw(&screen).is_empty(), "scenario {name} drew nothing");
    }
}
