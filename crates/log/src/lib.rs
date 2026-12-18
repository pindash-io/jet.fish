// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Diagnostic logging for the terminal.
//!
//! Installs a logger that reports spans to stderr, with the log level
//! following `RUST_LOG`.
//!
//! # Examples
//!
//! [`escape_bytes`] renders a byte stream as printable or escaped text:
//!
//! ```
//! use jetfish_log::escape_bytes;
//!
//! let escaped = escape_bytes(b"\x1b[2J");
//! assert_eq!(escaped.as_str(), "\\x1b[2J");
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
mod log;

pub use log::{TraceFrame, escape_bytes, flush, init};
