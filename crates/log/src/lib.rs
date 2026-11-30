// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The `JETFISH_LOG` diagnostic logger: PTY and layout tracing, gated by that
//! variable.

#![warn(missing_debug_implementations)]
#![deny(missing_docs)]

mod log;

pub use log::{Log, Trace, TraceFrame, escape_bytes};
