// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal runtime, a generic shell over a PTY.
//!
//! Provides a generic term shell, the PTY reader thread and input encoding.

#![deny(missing_docs)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
pub mod pty;
pub mod term;
pub mod termio;
mod utils;
mod wake_throttle;

pub use pty::PtyResume;
pub use term::{Cadence, Term, TermExt};
pub use termio::register;
pub use utils::{paste_bytes, write_fd_all};
pub use wake_throttle::WakeSlot;
