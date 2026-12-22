// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Input coalescing constants.

/// The coalesce window for input, one frame.
pub const SETTLE_MS: u64 = 16;

/// The coalesce window for the MAIN-screen SIGWINCH, ~one frame.
pub const SIGWINCH_COALESCE_MS: u64 = 25;
