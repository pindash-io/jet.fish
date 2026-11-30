// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Engine poll-loop latency: data arrival -> `layout_gen` bump.
#![allow(missing_docs, reason = "criterion-generated bench entrypoints")]

use std::time::Duration;

use criterion::{
    BatchSize, Criterion, black_box, criterion_group, criterion_main,
};

use jetfish_cell::{CellTerm, bench_term};
use jetfish_engine::Lifecycle;

fn poll_until_bump(ct: &mut CellTerm, step: Duration) {
    let target = ct.layout_generation().wrapping_add(1);
    loop {
        let _ = ct.poll().unwrap();
        if ct.layout_generation() >= target {
            break;
        }
        std::thread::sleep(step);
    }
}

/// Benchmark the poll-loop latency: data arrival → `layout_gen` bump.
fn bench_poll(c: &mut Criterion) {
    let mut group = c.benchmark_group("poll_latency");
    group.sample_size(30);

    // The `?2026 l` edge must bump the layout immediately (no settle).
    group.bench_function("sync_end", |b| {
        b.iter_batched(
            || {
                let (mut ct, tx) = bench_term();
                tx.send(b"\x1b[?2026hX".to_vec()).unwrap();
                let _ = ct.poll().unwrap();
                (ct, tx)
            },
            |(mut ct, tx)| {
                tx.send(b"\x1b[?2026l".to_vec()).unwrap();
                black_box(ct.poll().unwrap());
            },
            BatchSize::SmallInput,
        );
    });

    // 1 byte: interactive echo coalesces at INTERACTIVE_SETTLE_MS.
    group.bench_function("interactive_settle", |b| {
        b.iter_batched(
            bench_term,
            |(mut ct, tx)| {
                tx.send(b"X".to_vec()).unwrap();
                poll_until_bump(&mut ct, Duration::from_millis(1));
            },
            BatchSize::SmallInput,
        );
    });

    // 4 KiB: bulk streaming settles one frame after the burst ends.
    group.bench_function("bulk_settle", |b| {
        b.iter_batched(
            bench_term,
            |(mut ct, tx)| {
                tx.send(vec![b'X'; 4096]).unwrap();
                poll_until_bump(&mut ct, Duration::from_millis(1));
            },
            BatchSize::SmallInput,
        );
    });

    group.finish();
}

criterion_group!(benches, bench_poll);
criterion_main!(benches);
