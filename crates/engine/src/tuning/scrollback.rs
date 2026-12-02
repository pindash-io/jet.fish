// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Scrollback caps and their environment overrides.

/// Maximum scrollback lines kept in memory before archiving to the
/// disk-backed scrollback log.
pub const LINES: usize = 5_000;

/// Floor for the ring during a burst.
///
/// It may grow to 2× [`LINES`], but never below this.
///
/// A tiny limit must not archive every chunk.
pub const BURST_TRIM_MIN: usize = 1_024;

/// Batch the final trim.
///
/// Let the ring grow this many lines past the limit before trimming
/// (amortizes the O(ring) re-anchor + arena rebuild).
pub const TRIM_BATCH: usize = 512;

/// Maximum disk-archived lines; once full, overflow is dropped (head
/// retention).
pub const DISK_LIMIT: usize = 100_000;

/// The in-memory cap, or `JETFISH_SCROLLBACK_LINES`.
#[must_use]
pub fn lines() -> usize {
    env_usize("JETFISH_SCROLLBACK_LINES", LINES)
}

/// The disk-archive cap, or `JETFISH_SCROLLBACK_DISK_LIMIT`.
#[must_use]
pub fn disk_limit() -> usize {
    env_usize("JETFISH_SCROLLBACK_DISK_LIMIT", DISK_LIMIT)
}

/// Parses an unsigned environment override, falling back to `fallback`.
#[must_use]
fn env_usize(key: &str, fallback: usize) -> usize {
    jetfish_protocol::env_usize(key).unwrap_or(fallback)
}
