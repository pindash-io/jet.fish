// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Read every given `JETFISH_LOG`, concatenate their `pty.out` streams into one
//! combined byte stream, and feed it through `vtty` → `jetfish_cell::CellScreen` to verify
//! the parser handles the full recorded history without panicking.
//!
//! Usage: cargo run -p `jetfish_replay` --example `verify_all` /tmp/jetfish-*.log

use jetfish_replay::{Chunk, draw, parse_log, replay};

fn main() {
    let paths: Vec<std::path::PathBuf> = std::env::args().skip(1).map(Into::into).collect();
    if paths.is_empty() {
        println!("usage: verify_all <log> [<log> ...]");
        std::process::exit(2);
    }

    let mut combined = Vec::new();
    let mut total_chunks = 0_usize;

    // Pass 1: read every log, concatenate its pty.out chunks into one stream.
    for p in &paths {
        let chunks = parse_log(p).unwrap_or_else(|e| {
            println!("cannot read {}: {e}", p.display());
            std::process::exit(1);
        });
        total_chunks += chunks.len();
        for c in &chunks {
            combined.extend_from_slice(&c.bytes);
        }
        println!("{}: {} chunks, {} bytes", p.display(), chunks.len(), {
            let mut n = 0_u64;
            for c in &chunks {
                n += c.bytes.len() as u64;
            }
            n
        });
    }

    println!(
        "total: {} chunks, {} stream bytes across {} logs",
        total_chunks,
        combined.len(),
        paths.len()
    );

    // Pass 2: feed the combined stream through vtty into a wide screen.
    let cols = 200_usize;
    let rows = 48_usize;
    let screen = replay(&[Chunk::new(0, combined.clone())], cols, rows);

    // Pass 3: draw + verify determinism (replay the same bytes again).
    let second = replay(&[Chunk::new(0, combined)], cols, rows);
    let snap = draw(&screen);
    assert_eq!(
        snap,
        draw(&second),
        "replay of the combined stream must be deterministic"
    );

    let out = std::env::var("VERIFY_OUT").unwrap_or_else(|_| "/tmp/verify-all.snap".into());
    std::fs::write(&out, &snap).unwrap_or_else(|e| {
        println!("cannot write {out}: {e}");
        std::process::exit(1);
    });

    println!("wrote {}", out);
    println!("{}", snap);
}
