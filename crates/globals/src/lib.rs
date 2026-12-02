// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Process-wide runtime flags.
//!
//! Blink and resize phases, bold-to-bright. A `std`-only leaf, so every layer
//! can read them.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]

mod blink;
mod bold;

pub use blink::Phase;
pub use bold::Bold;
