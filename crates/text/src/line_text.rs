// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text-only layout helpers (char boundaries, line ranges, span remap).
//! Depends on `jetfish_protocol`, not parley/vello, so it lives here next to
//! the rasterization instead of `jetfish_layout`.

/// Byte ranges of every line in `text` (split on `\n`).
pub use jetfish_protocol::text_line_ranges;

/// Byte→state mapping for the assembled visible window: each combined-text
/// segment `[start, end)` maps to a `state.text` byte (`usize::MAX` for
/// archived content whose state bytes are unknown).
#[derive(Default, Debug)]
pub struct SpanMap {
    /// (`combined_start`, `combined_end`, `state_base`) segments, sorted.
    segments: Vec<(usize, usize, usize)>,
}

impl SpanMap {
    /// An empty map.
    #[must_use]
    pub const fn new() -> Self {
        Self { segments: Vec::new() }
    }

    /// Record one segment: combined text `[start, end)` starts at state byte
    /// `base`.
    pub fn push(&mut self, start: usize, end: usize, base: usize) {
        self.segments.push((start, end, base));
    }

    /// Map a combined-text byte to a `state.text` byte (or `usize::MAX` for
    /// archived content).
    #[must_use]
    pub fn to_state_byte(&self, byte: usize, text_len: usize) -> usize {
        // Segments are pushed in ascending order, so binary-search the last
        // segment whose start is <= `byte`, then check its end. O(log n)
        // instead of a linear scan: this runs once per visible cell.
        let idx = self.segments.partition_point(|&(s, _, _)| s <= byte);
        if let Some(&(s, e, base)) = self.segments.get(idx.wrapping_sub(1))
            && byte < e
        {
            if base == usize::MAX {
                return usize::MAX;
            }
            return (base + (byte - s)).min(text_len);
        }
        usize::MAX
    }
}
