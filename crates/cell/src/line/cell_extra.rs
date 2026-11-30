// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Heap-allocated rare data for a cell: hyperlink URL (OSC 8) and combining
//! marks (zero-width grapheme continuations).

use std::sync::Arc;

use compact_str::CompactString;

use jetfish_command::Hyperlink;

/// Heap-allocated rare data for a cell: hyperlink URL (OSC 8) and combining
/// marks (zero-width grapheme continuations). Owned by the line's extras
/// table, not by individual cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellExtra {
    pub(crate) hyperlink: Option<Arc<Hyperlink>>,
    pub(crate) combining: Option<Arc<CompactString>>,
    /// The first combining mark's style id, recorded only when it differs
    /// from the base cell's style (a later `space + mark + mark` promotion
    /// hands it back: the seed-14 reverse/red-pen cases).
    pub(crate) mark_style: Option<u16>,
}

impl CellExtra {
    pub(crate) fn hyperlink(&self) -> Option<&str> {
        self.hyperlink.as_deref().map(|h| h.uri.as_str())
    }

    pub(crate) fn combining(&self) -> Option<&str> {
        self.combining.as_deref().map(|s| s.as_str())
    }
}
