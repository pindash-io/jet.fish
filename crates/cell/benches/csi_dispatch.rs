// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `CSI` dispatch latency: text-then-CSI and multi-effect `SGR` hot paths.
#![allow(missing_docs, reason = "criterion-generated bench entrypoints")]

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use jetfish_command::{Csi, CsiCtx};
use jetfish_engine::Lifecycle;
use jetfish_term::{CellTerm, bench_term};

/// Feeds a chunk and drains it through one `poll`.
fn drain_once(ct: &mut CellTerm, tx: &std::sync::mpsc::Sender<Vec<u8>>, bytes: &[u8]) {
    tx.send(bytes.to_vec()).unwrap();
    black_box(ct.poll().unwrap());
}

fn bench_csi_dispatch(c: &mut Criterion) {
    let mut group = c.benchmark_group("csi_dispatch");
    group.sample_size(100);

    // Text burst + cursor-up: exercises the flush-then-dispatch path.
    group.bench_function("text_then_move", |b| {
        b.iter_batched(
            bench_term,
            |(mut ct, tx)| drain_once(&mut ct, &tx, b"hello world, hello world\x1b[10A"),
            criterion::BatchSize::SmallInput,
        );
    });

    // Text burst + 3-effect SGR: exercises the multi-effect SGR apply path.
    group.bench_function("text_then_sgr", |b| {
        b.iter_batched(
            bench_term,
            |(mut ct, tx)| drain_once(&mut ct, &tx, b"hello world, hello world\x1b[1;31;44m"),
            criterion::BatchSize::SmallInput,
        );
    });

    // A bare non-fast-path CSI (scroll-up): exercises `Csi::parse` directly.
    group.bench_function("csi_parse", |b| {
        b.iter_batched(
            bench_term,
            |(mut ct, tx)| drain_once(&mut ct, &tx, b"\x1b[5S"),
            criterion::BatchSize::SmallInput,
        );
    });

    group.finish();

    // Direct `Csi::parse`, no mpsc/poll noise.
    let mut parse = c.benchmark_group("csi_parse_direct");
    let ctx = CsiCtx::default();
    parse.bench_function("motion", |b| {
        b.iter(|| black_box(Csi::parse(&[10], 0, &[], b'A', ctx)));
    });
    parse.bench_function("sgr", |b| {
        b.iter(|| black_box(Csi::parse(&[1, 31, 44], 0, &[], b'm', ctx)));
    });
    parse.bench_function("scroll", |b| {
        b.iter(|| black_box(Csi::parse(&[5], 0, &[], b'S', ctx)));
    });
    parse.finish();
}

criterion_group!(benches, bench_csi_dispatch);
criterion_main!(benches);
