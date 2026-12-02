// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The terminal runtime, providing a generic term shell, the PTY reader thread
//! and input encoding.

#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]

pub mod pty;
pub mod term;
pub mod termio;
mod utils;

pub use term::{Cadence, Term, TermExt};
pub use termio::register;
pub use utils::paste_bytes;
