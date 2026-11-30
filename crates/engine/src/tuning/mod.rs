// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal runtime tuning: scrollback caps, input coalescing, cursor
//! geometry, and the layout overrides the host may set once at startup.

mod cursor;
mod input;
mod layout;
mod scrollback;

pub use cursor::{
    BAR_WIDTH as CURSOR_BAR_WIDTH,
    HOLLOW_BORDER_WIDTH as CURSOR_HOLLOW_BORDER_WIDTH, STYLE as CURSOR_STYLE,
    UNDERLINE_HEIGHT as CURSOR_UNDERLINE_HEIGHT,
};
pub use input::{
    SETTLE_MS as INTERACTIVE_SETTLE_MS, SIGWINCH_COALESCE_MS, debounce,
    set_debounce,
};
pub use jetfish_protocol::Debounce;
pub use layout::{line_height, set_line_height};
pub use scrollback::{
    BURST_TRIM_MIN as SCROLLBACK_BURST_TRIM_MIN,
    DISK_LIMIT as SCROLLBACK_DISK_LIMIT, LINES as SCROLLBACK_LINES,
    TRIM_BATCH as SCROLLBACK_TRIM_BATCH, disk_limit as scrollback_disk_limit,
    lines as scrollback_lines,
};

#[cfg(test)]
#[path = "../../tests/tuning/mod.rs"]
mod tests;
