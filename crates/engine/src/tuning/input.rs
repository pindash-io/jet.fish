// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input coalescing constants.

/// The coalesce window for input, one frame.
///
/// A one-shot burst repaints one frame after it goes quiet. A continuous
/// stream hits the throttle instead.
pub const SETTLE_MS: u64 = 16;

/// The coalesce window for the MAIN-screen SIGWINCH, ~one frame.
///
/// The first resize arms a one-shot timer. The child gets the latest size.
pub const SIGWINCH_COALESCE_MS: u64 = 25;
