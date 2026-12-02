// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Measure the full `CellTerm::layout` cost per `SCP` progress update.
#![allow(missing_docs, reason = "criterion-generated bench entrypoints")]

use criterion::{Criterion, black_box, criterion_group, criterion_main};

use jetfish_engine::Rendering;
use jetfish_term::bench_term;

/// Benchmark the `SCP` progress-bar update.
///
/// `\r` + text + `CSI K` + layout.
fn bench_scp(c: &mut Criterion) {
    let mut group = c.benchmark_group("scp_render");
    group.bench_function("progress_update", |b| {
        let (mut ct, _tx) = bench_term();
        let mut chunk = Vec::new();
        let mut i = 0_usize;
        b.iter(|| {
            let text = format!(
                "somefile.dat  {:3}%  123MB  45.{:02}MB/s  00:02  ",
                i % 100,
                i % 100
            );
            chunk.clear();
            chunk.extend_from_slice(b"\r");
            chunk.extend_from_slice(text.as_bytes());
            chunk.extend_from_slice(b"\x1b[K");
            ct.0.parser.advance(&mut ct.0.state, &chunk);
            ct.0.state.flush();
            black_box(ct.layout(800.0, 0.0, 400.0).unwrap());
            i += 1;
        });
    });
    group.finish();
}

criterion_group!(benches, bench_scp);
criterion_main!(benches);
