// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Timestamped PTY-output chunk model.

/// A timestamped PTY-output chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// The timestamp, ms since the stream start.
    pub ts_ms: u64,
    /// The PTY output bytes.
    pub bytes: Vec<u8>,
}

impl Chunk {
    /// Creates a chunk with the given timestamp and bytes.
    #[must_use]
    pub const fn new(ts_ms: u64, bytes: Vec<u8>) -> Self {
        Self { ts_ms, bytes }
    }
}

/// Splits a raw byte stream into timestamped chunks, simulating fixed-size
/// PTY reads spaced `ms_per_chunk` apart.
#[must_use]
pub fn chunkify(bytes: &[u8], chunk_size: usize, ms_per_chunk: u64) -> Vec<Chunk> {
    let size = chunk_size.max(1);
    bytes
        .chunks(size)
        .enumerate()
        .map(|(i, c)| Chunk::new(i as u64 * ms_per_chunk, c.to_vec()))
        .collect()
}
