// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Disk-backed scrollback archive: an append-only mmap'd log. [`ScrollbackLog`]
//! stores `(seq, content)` lines; head retention advances the offset for every
//! line but stores only the `seq < limit` head.
//!
//! A small in-memory offset index, rebuilt by one scan on open, turns range
//! and single fetches into binary searches.

#![expect(
    missing_debug_implementations,
    reason = "Terminal state structs are large and Debug is not needed"
)]

mod free_pages;
mod mmap;
pub use mmap::ScrollbackLog;
