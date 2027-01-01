// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Dense-ASCII streaming profile target: 20 MiB of `\r\n`-terminated
//! 118-col lines (the witty `dense_ascii` shape), decomposing the bulk-parse,
//! chunked-parse, channel, and poll pipelines.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_ascii`

use std::time::Instant;

use jetfish_cell::CellScreen;
use jetfish_engine::Lifecycle;
use jetfish_geometry::Grid;
use jetfish_term::bench_term;

const TARGET: usize = 20 * 1024 * 1024;
const COLS: usize = 120;
const ROWS: usize = 40;
const CHUNK: usize = 1024;
const BATCH: usize = 256;

fn dense_ascii(target: usize, cols: usize) -> Vec<u8> {
    let line_width = (cols - 2).max(20);
    const ALPHA: &[u8; 62] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut out = Vec::with_capacity(target + line_width);
    let mut line_no = 0usize;
    while out.len() < target {
        let prefix = format!("{line_no:06} ");
        out.extend_from_slice(prefix.as_bytes());
        let body = line_width - prefix.len();
        for i in 0..body {
            out.push(ALPHA[(line_no.wrapping_mul(37).wrapping_add(i * 13)) % ALPHA.len()]);
        }
        out.extend_from_slice(b"\r\n");
        line_no += 1;
    }
    out.truncate(target);
    out
}

fn throughput(total_ns: u128, bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0) / (total_ns as f64 / 1e9)
}

fn main() {
    let payload = dense_ascii(TARGET, COLS);
    let iters = std::env::args().nth(1).and_then(|s| s.parse::<usize>().ok()).unwrap_or(5);

    // 1. Chunked parse: 1 KiB advances + flush, no channel.
    let mut chunked_ns = 0_u128;
    for _ in 0..iters {
        let mut s = CellScreen::new(Grid::new(COLS, 0));
        s.set_rows(ROWS);
        s.reserve_lines(100_000);
        let mut p = vtty::Parser::new();
        let t0 = Instant::now();
        for c in payload.chunks(CHUNK) {
            p.advance(&mut s, c);
        }
        s.flush();
        chunked_ns += t0.elapsed().as_nanos();
    }
    println!("chunked_parse:      {:8.1} MiB/s", throughput(chunked_ns, TARGET * iters));

    // 2. Channel + recv + parse: send 1 KiB chunks, drain via try_recv, no poll.
    let mut chan_ns = 0_u128;
    for _ in 0..iters {
        let (mut ct, tx) = bench_term();
        ct.0.state.set_rows(ROWS);
        ct.0.state.reserve_lines(100_000);
        let t0 = Instant::now();
        for c in payload.chunks(CHUNK) {
            tx.send(c.to_vec()).unwrap();
        }
        while let Ok(data) = ct.0.pty_rx.try_recv() {
            ct.0.parser.advance(&mut ct.0.state, &data);
        }
        ct.0.state.flush();
        chan_ns += t0.elapsed().as_nanos();
    }
    println!("channel+recv+parse: {:8.1} MiB/s", throughput(chan_ns, TARGET * iters));

    // 3. Batched poll: send BATCH chunks, then one poll drains them.
    let mut poll_ns = 0_u128;
    for _ in 0..iters {
        let (mut ct, tx) = bench_term();
        ct.0.state.set_rows(ROWS);
        ct.0.state.reserve_lines(100_000);
        let t0 = Instant::now();
        for batch in payload.chunks(CHUNK * BATCH) {
            for c in batch.chunks(CHUNK) {
                tx.send(c.to_vec()).unwrap();
            }
            let _ = ct.poll().unwrap();
        }
        poll_ns += t0.elapsed().as_nanos();
    }
    println!("batched_poll:       {:8.1} MiB/s", throughput(poll_ns, TARGET * iters));
}
