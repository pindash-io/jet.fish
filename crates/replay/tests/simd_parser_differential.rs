// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Differential simd vs scalar cell-screen parser probe.
//!
//! The live app (`jetfish_runtime::Term`) runs `vtty::Parser::with_simd()`,
//! while the conformance/replay suites historically used `Parser::new()`
//! (scalar). This test feeds the same corpus through both parsers into a
//! fresh `CellScreen` and asserts the observable state is identical, so a
//! simd scan/decode divergence cannot silently reach production.

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use jetfish_replay::{dump, generate, onlcr};

fn run_whole(bytes: &[u8], simd: bool) -> (String, String, usize) {
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(24);
    let mut p = if simd {
        vtty::Parser::with_simd()
    } else {
        vtty::Parser::new()
    };
    p.advance(&mut s, bytes);
    s.flush();
    (
        dump(&s, 24),
        String::from_utf8(s.text.clone()).unwrap(),
        s.styles.len(),
    )
}

fn run(bytes: &[u8], simd: bool) -> (String, String, usize) {
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(24);
    let mut p = if simd {
        vtty::Parser::with_simd()
    } else {
        vtty::Parser::new()
    };
    // Chunked feeding exercises the partial CSI / partial UTF-8 paths, not
    // just whole-buffer parsing.
    let mut i = 0;
    while i < bytes.len() {
        let n = (1 + bytes[i] as usize % 64).min(bytes.len() - i);
        p.advance(&mut s, &bytes[i..i + n]);
        i += n;
    }
    s.flush();
    (
        dump(&s, 24),
        String::from_utf8(s.text.clone()).unwrap(),
        s.styles.len(),
    )
}

#[test]
fn simd_matches_scalar() {
    let mut cases: Vec<Vec<u8>> = vec![generate::hostile_bytes()];
    for seed in [0_u64, 1, 42, 0xdead_beef] {
        for len in [1_usize, 64, 256, 4096, 65536] {
            cases.push(generate::random_bytes(seed, len));
        }
    }
    for (name, b) in generate::scenarios() {
        let _ = name;
        cases.push(onlcr(b));
    }

    for (i, bytes) in cases.iter().enumerate() {
        let a = run(bytes, false);
        let b = run(bytes, true);
        assert_eq!(a, b, "SIMD divergence in case {i} ({} bytes)", bytes.len());
    }

    // Regression: 33+ consecutive 3-byte leads in one buffer fill the simd
    // 4-wide batch exactly (8 × 4 = 32) and then hit `push_cp`'s flush-at-32
    // invariant (vtty utf8.rs panic: index 32 into len-32 buf). The whole
    // buffer must be fed at once: chunking breaks the simd window.
    let cjk = "界".repeat(40).into_bytes();
    let a = run_whole(&cjk, false);
    let b = run_whole(&cjk, true);
    assert_eq!(a, b, "SIMD divergence on the 3-byte-lead batch");
}
