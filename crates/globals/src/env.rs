// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Environment overrides for the runtime-tuning knobs.

/// The cap on an explicit thread-count override.
///
/// A bogus `JETFISH_*_THREADS` value can't spawn thousands of threads.
pub const MAX_THREAD_OVERRIDE: usize = 64;

/// Parses an unsigned environment override, `None` when unset or invalid.
#[must_use]
pub fn env_usize(key: &str) -> Option<usize> {
    std::env::var(key).ok().and_then(|s| s.trim().parse().ok())
}
