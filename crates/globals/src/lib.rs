// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Process-wide runtime flags, knobs, and shared primitives.
//!
//! Holds the blink and resize phases, the bold-to-bright flag, the runtime
//! overrides, debounce, line height, scrollback, and the std lock/env helpers.
//! The atomics are `no_std`. The rest is behind the default `std` feature.
//!
//! # Examples
//!
//! The flags are process-wide atomics, read and written through [`Phase`] and
//! [`Bold`]:
//!
//! ```
//! use jetfish_globals::{Bold, Phase};
//!
//! Phase::set_resizing(true);
//! assert!(Phase::is_resizing());
//! Phase::set_resizing(false);
//!
//! Bold::set_bright(true);
//! assert!(Bold::is_bright());
//! Bold::set_bright(false);
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
#[cfg(feature = "std")]
extern crate std;

mod blink;
mod bold;
#[cfg(feature = "std")]
mod debounce;
#[cfg(feature = "std")]
mod env;
#[cfg(feature = "std")]
mod line_height;
#[cfg(feature = "std")]
mod scrollback;
#[cfg(feature = "std")]
mod sync;

pub use blink::Phase;
pub use bold::Bold;
#[cfg(feature = "std")]
pub use debounce::{Debounce, debounce, set_debounce};
#[cfg(feature = "std")]
pub use env::{MAX_THREAD_OVERRIDE, env_usize};
#[cfg(feature = "std")]
pub use line_height::{line_height, set_line_height};
#[cfg(feature = "std")]
pub use scrollback::{
    SCROLLBACK_BURST_TRIM_MIN, SCROLLBACK_DISK_LIMIT, SCROLLBACK_LINES, SCROLLBACK_TRIM_BATCH,
    scrollback_disk_limit, scrollback_lines,
};
#[cfg(feature = "std")]
pub use sync::lock;
