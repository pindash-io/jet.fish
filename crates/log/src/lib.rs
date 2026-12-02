// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The diagnostic logger, gated by `JETFISH_LOG`, writing PTY trace lines and
//! layout timings.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]

mod log;

pub use log::{Log, TraceFrame, escape_bytes};
