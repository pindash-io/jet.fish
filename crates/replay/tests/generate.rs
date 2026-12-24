// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Synthetic stream generator tests.

use jetfish_replay::generate::{Rng, scenarios};

#[test]
fn rng_is_deterministic() {
    let mut a = Rng::new(42);
    let mut b = Rng::new(42);
    for _ in 0..100 {
        assert_eq!(a.byte(), b.byte());
    }
}

#[test]
fn scenarios_are_non_empty() {
    assert!(!scenarios().is_empty());
    for (name, bytes) in scenarios() {
        assert!(!bytes.is_empty(), "scenario {name} is empty");
    }
}
