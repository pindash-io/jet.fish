// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-span text mapping.

/// Byte→state mapping for the visible window.
///
/// Each combined-text segment `[start, end)` maps to a `state.text` byte
/// (`usize::MAX` when archived).
#[derive(Default, Debug)]
pub struct SpanMap {
    /// (`combined_start`, `combined_end`, `state_base`) segments, sorted.
    segments: Vec<(usize, usize, usize)>,
}

impl SpanMap {
    /// An empty map.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            segments: Vec::new(),
        }
    }

    /// Records one segment.
    ///
    /// Combined text `[start, end)` starts at state byte `base`.
    pub fn push(&mut self, start: usize, end: usize, base: usize) {
        self.segments.push((start, end, base));
    }

    /// Maps a combined-text byte to a `state.text` byte (or `usize::MAX` for
    /// archived content).
    #[must_use]
    pub fn to_state_byte(&self, byte: usize, text_len: usize) -> usize {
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
