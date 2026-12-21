// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Scrollback caps and their environment overrides.

/// The maximum scrollback lines kept in memory, before archiving to the
/// disk-backed scrollback log.
pub const SCROLLBACK_LINES: usize = 5_000;

/// The floor for the ring during a burst.
///
/// It may grow to 2x [`SCROLLBACK_LINES`] but never below this, which keeps a
/// tiny limit from archiving every chunk.
pub const SCROLLBACK_BURST_TRIM_MIN: usize = 1_024;

/// The number of lines the ring grows past the limit before the final trim.
///
/// Amortizes the O(n) ring re-anchor and arena rebuild.
pub const SCROLLBACK_TRIM_BATCH: usize = 512;

/// The maximum disk-archived lines.
///
/// Once full, overflow is dropped, head retention.
pub const SCROLLBACK_DISK_LIMIT: usize = 100_000;

/// Returns the in-memory cap, or `JETFISH_SCROLLBACK_LINES`.
#[must_use]
pub fn scrollback_lines() -> usize {
    crate::env_usize("JETFISH_SCROLLBACK_LINES").unwrap_or(SCROLLBACK_LINES)
}

/// Returns the disk-archive cap, or `JETFISH_SCROLLBACK_DISK_LIMIT`.
#[must_use]
pub fn scrollback_disk_limit() -> usize {
    crate::env_usize("JETFISH_SCROLLBACK_DISK_LIMIT").unwrap_or(SCROLLBACK_DISK_LIMIT)
}
