// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Disk-backed scrollback, an append-only memory-mapped log of `(seq, content)`
//! rows.

#![deny(missing_docs)]

mod free_pages;
mod mmap;
pub use mmap::ScrollbackLog;
