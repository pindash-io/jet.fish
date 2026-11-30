// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Disk-backed scrollback: an append-only mmap'd log of `(seq, content)`.

mod free_pages;
mod mmap;
pub use mmap::ScrollbackLog;
