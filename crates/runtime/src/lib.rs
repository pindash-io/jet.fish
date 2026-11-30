// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal runtime: engine shell, PTY reader thread, input encoding.

pub mod pty;
pub mod term;
pub mod termio;
mod utils;

pub use term::{Cadence, Term, TermExt};
pub use termio::register;
pub use utils::paste_bytes;
