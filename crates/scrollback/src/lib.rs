// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Disk-backed append-only memory-mapped scrollback archive.
//!
//! A [`ScrollbackLog`] stores `(seq, content)` rows after a 64-byte header,
//! appends them to an mmap-backed file, and binary-searches its rebuilt offset
//! index to fetch by sequence number. Cold pages are `madvise`d away.
//!
//! # Examples
//!
//! Open a fresh archive, append a line, and fetch it back by sequence number:
//!
//! ```no_run
//! use jetfish_scrollback::ScrollbackLog;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut log = ScrollbackLog::open_unique()?;
//! log.insert(0, "first line")?;
//! assert_eq!(log.len(), 1);
//! assert_eq!(log.fetch_line(0).as_deref(), Some("first line"));
//! # Ok(())
//! # }
//! ```

#![deny(missing_docs)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
mod free_pages;
mod mmap;
pub use mmap::ScrollbackLog;
