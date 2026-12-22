// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The deferred printable run, buffered text until a control flushes it.

use alloc::string::String;
use alloc::vec::Vec;

/// A deferred printable run, text buffered until a control flushes it.
#[derive(Debug)]
pub(crate) struct PendingRun {
    /// The buffered text, always valid UTF-8.
    pub(crate) text: String,
    /// The per-char widths in lockstep with `text`, 0 for a mark, 1/2 for a base.
    pub(crate) widths: Vec<u8>,
    /// The cached sum of `widths`.
    pub(crate) width: usize,
    /// True when a char's DFA width differs from its single-char width.
    pub(crate) dfa: bool,
    /// True while every buffered char is ASCII.
    pub(crate) ascii: bool,
}

impl PendingRun {
    /// Creates a fresh run with pre-sized buffers.
    pub(crate) fn new() -> Self {
        Self {
            text: String::with_capacity(256),
            widths: Vec::with_capacity(256),
            width: 0,
            dfa: false,
            ascii: true,
        }
    }

    /// Returns `true` if the run is empty.
    #[inline]
    pub(crate) const fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Asserts the debug-only width invariants.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_assert_valid(&self) {
        if !self.dfa {
            debug_assert_eq!(
                self.widths.len(),
                self.text.chars().count(),
                "per-char widths out of lockstep with the text"
            );
            debug_assert_eq!(
                self.width,
                self.widths.iter().map(|&w| w as usize).sum::<usize>(),
                "cached width out of lockstep with the per-char widths"
            );
        }
    }

    /// Takes the buffered run for a flush, leaving an empty run in place.
    pub(crate) fn take(&mut self) -> Self {
        core::mem::take(self)
    }
}

impl Default for PendingRun {
    /// Returns an empty run with no allocation.
    #[inline]
    fn default() -> Self {
        Self { text: String::new(), widths: Vec::new(), width: 0, dfa: false, ascii: true }
    }
}
