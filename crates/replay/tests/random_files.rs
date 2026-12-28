// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Deterministic random vt streams on disk, replayed with no panic.

use jetfish_replay::{Chunk, draw, generate, replay};

/// Unique-per-call suffix so concurrent tests never share a temp file.
static FILE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Writes random bytes to a temp file, replays them, returns the snapshot.
fn replay_file(seed: u64, len: usize) -> String {
    let bytes = generate::random_bytes(seed, len);
    let seq = FILE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // The pid makes the path unique across nextest processes too; `FILE_SEQ`
    // alone restarts at zero in each process.
    let path = std::env::temp_dir().join(format!(
        "jetfish-fuzz-{}-{seed}-{len}-{seq}.vt",
        std::process::id()
    ));
    std::fs::write(&path, &bytes).unwrap();
    let read = std::fs::read(&path).unwrap();
    assert_eq!(read, bytes, "file round-trip must be byte-exact");
    let screen = replay(&[Chunk::new(0, read)], 80, 24);
    draw(&screen).to_string()
}

#[test]
fn random_files_do_not_panic() {
    for seed in [0_u64, 1, 42, 0xdead_beef] {
        for len in [0_usize, 1, 64, 1024, 16384, 65536] {
            let _ = replay_file(seed, len);
        }
    }
}

#[test]
fn random_files_are_deterministic() {
    for seed in [0_u64, 7, 42, 0x1234_5678_9abc_def0] {
        for len in [64_usize, 4096, 16384] {
            let a = replay_file(seed, len);
            let b = replay_file(seed, len);
            assert_eq!(a, b, "seed {seed} len {len} diverged");
        }
    }
}
