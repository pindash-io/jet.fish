// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::sync::{Arc, LazyLock};

use vello_cpu::peniko::{Blob, FontData};

use super::*;

/// A shared empty font.
///
/// Every `run` reuses it so `font_id` is stable.
static FONT: LazyLock<FontData> =
    LazyLock::new(|| FontData::new(Blob::new(Arc::new(Vec::<u8>::new())), 0));

/// A minimal outline run (the only case these tests exercise).
fn run(font_size: f32) -> GlyphRunInfo {
    GlyphRunInfo::new(
        &FONT,
        font_size,
        font_size.to_bits(),
        jetfish_primitive::GlyphKind::Outline,
        Vec::new(),
        0,
        0.0,
        Vec::new(),
        0.0,
    )
}

/// Different font sizes must not share a cache key.
///
/// Each split keeps its own-size glyphs in the shared atlas (a zoomed split
/// stops probing its old size while other splits at that size keep it alive).
#[test]
fn cache_key_isolates_font_sizes() {
    assert_ne!(run(14.0).cache_key(), run(16.0).cache_key());
}

/// Two splits at the same size share one glyph.
#[test]
fn cache_key_shares_identical_size() {
    assert_eq!(run(14.0).cache_key(), run(14.0).cache_key());
}
