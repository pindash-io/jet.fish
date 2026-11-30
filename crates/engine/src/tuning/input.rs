// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input coalescing and its runtime overrides.

use std::sync::OnceLock;

use jetfish_protocol::Debounce;

/// Coalesce window for input, one frame. A one-shot burst repaints one frame
/// after it goes quiet; a continuous stream hits the throttle instead.
pub const SETTLE_MS: u64 = 16;

/// Coalesce window for the MAIN-screen SIGWINCH (~one frame). The first
/// resize arms a one-shot timer; the child gets the latest size.
pub const SIGWINCH_COALESCE_MS: u64 = 25;

static DEBOUNCE: OnceLock<Debounce> = OnceLock::new();

/// Override the debounce knobs (call once at startup, before engines spawn).
pub fn set_debounce(d: Debounce) {
    let _ = DEBOUNCE.set(d);
}

/// The active debounce knobs (defaults, or the host's override).
#[must_use]
pub fn debounce() -> Debounce {
    *DEBOUNCE.get_or_init(Debounce::default)
}
