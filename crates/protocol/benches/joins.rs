// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The hardcoded `joins_*` versus the `Insc`-driven predicates.
#![allow(missing_docs, reason = "criterion-generated bench entrypoints")]

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use jetfish_protocol::{joins_following_base, joins_preceding_base};

/// The old hardcoded `joins_preceding_base`.
#[inline]
const fn old_joins_preceding(c: char) -> bool {
    matches!(c, '\u{0E30}' | '\u{0E32}' | '\u{0EAD}' | '\u{0EB0}' | '\u{0EB2}' | '\u{0EBD}')
        || matches!(
            vtty_width::Properties::get(c).gcb(),
            vtty_width::Gcb::Extend | vtty_width::Gcb::SpacingMark
        )
}

/// The old hardcoded `joins_following_base`.
#[inline]
const fn old_joins_following(c: char) -> bool {
    matches!(
        c,
        '\u{0EC0}'..='\u{0EC4}' | '\u{17D2}' | '\u{1031}' | '\u{1039}' | '\u{0DCA}' | '\u{0D4D}'
    )
}

/// ASCII, the hot path, every printable byte.
fn ascii_corpus() -> Vec<char> {
    (0x20..=0x7E).map(|cp| char::from_u32(cp).unwrap()).collect()
}

/// The Indic blocks the predicates actually decide on.
fn indic_corpus() -> Vec<char> {
    (0x0900..0x0D7F)
        .chain(0x0E00..0x0E7F) // Thai
        .chain(0x0E80..0x0EFF) // Lao
        .chain(0x0F00..0x0FFF) // Tibetan
        .chain(0x1000..0x109F) // Myanmar
        .chain(0x1780..0x17FF) // Khmer
        .chain(0x1900..0x1A7F) // Tai Tham / Tai Le
        .filter_map(char::from_u32)
        .collect()
}

fn bench(c: &mut Criterion) {
    let ascii = ascii_corpus();
    let indic = indic_corpus();

    let mut group = c.benchmark_group("joins_ascii");
    group.bench_function("old_preceding", |b| {
        b.iter(|| ascii.iter().fold(false, |acc, &c| acc ^ old_joins_preceding(black_box(c))));
    });
    group.bench_function("new_preceding", |b| {
        b.iter(|| ascii.iter().fold(false, |acc, &c| acc ^ joins_preceding_base(black_box(c))));
    });
    group.finish();

    let mut group = c.benchmark_group("joins_indic");
    group.bench_function("old_preceding", |b| {
        b.iter(|| indic.iter().fold(false, |acc, &c| acc ^ old_joins_preceding(black_box(c))));
    });
    group.bench_function("new_preceding", |b| {
        b.iter(|| indic.iter().fold(false, |acc, &c| acc ^ joins_preceding_base(black_box(c))));
    });
    group.bench_function("old_following", |b| {
        b.iter(|| indic.iter().fold(false, |acc, &c| acc ^ old_joins_following(black_box(c))));
    });
    group.bench_function("new_following", |b| {
        b.iter(|| indic.iter().fold(false, |acc, &c| acc ^ joins_following_base(black_box(c))));
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
