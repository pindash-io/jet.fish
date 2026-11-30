// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Process-wide runtime flags: blink and resize phases, bold-to-bright. A
//! `std`-only leaf, so every layer can read them.

#![warn(missing_debug_implementations)]
#![deny(missing_docs)]

mod blink;
mod bold;

pub use blink::Phase;
pub use bold::Bold;
