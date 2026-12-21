// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input/layout debounce override.

use std::sync::OnceLock;

pub use jetfish_protocol::Debounce;

static DEBOUNCE: OnceLock<Debounce> = OnceLock::new();

/// Overrides the debounce knobs. Call once at startup, before engines spawn.
pub fn set_debounce(d: Debounce) {
    let _ = DEBOUNCE.set(d);
}

/// Returns the active debounce knobs, defaults, or the host's override.
#[must_use]
pub fn debounce() -> Debounce {
    *DEBOUNCE.get_or_init(Debounce::default)
}
