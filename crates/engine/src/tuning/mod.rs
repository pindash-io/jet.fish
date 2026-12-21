// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal tuning constants.
//!
//! Compile-time cursor geometry and input coalescing. The runtime overrides,
//! debounce, line height, scrollback live in `jetfish_globals`.

mod cursor;
mod input;

pub use cursor::{
    BAR_WIDTH as CURSOR_BAR_WIDTH, HOLLOW_BORDER_WIDTH as CURSOR_HOLLOW_BORDER_WIDTH,
    STYLE as CURSOR_STYLE, UNDERLINE_HEIGHT as CURSOR_UNDERLINE_HEIGHT,
};
pub use input::{SETTLE_MS as INTERACTIVE_SETTLE_MS, SIGWINCH_COALESCE_MS};
