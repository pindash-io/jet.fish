// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Heap-allocated rare data for a cell.
//!
//! Hyperlink URL (OSC 8) and combining marks (zero-width grapheme
//! continuations).

use std::sync::Arc;

use compact_str::CompactString;

use jetfish_protocol::Hyperlink;

/// Heap-allocated rare data for a cell.
///
/// Hyperlink URL (OSC 8) and combining marks (zero-width grapheme
/// continuations). Owned by the line's extras table, not by individual cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellExtra {
    /// OSC 8 hyperlink, shared by the cells in a link.
    pub hyperlink: Option<Arc<Hyperlink>>,
    /// Zero-width combining marks (grapheme continuations).
    pub combining: Option<Arc<CompactString>>,
    /// The first combining mark's style id, recorded only when it differs
    /// from the base cell's style (a later `space + mark + mark` promotion
    /// hands it back: the seed-14 reverse/red-pen cases).
    pub mark_style: Option<u16>,
}

impl CellExtra {
    /// The hyperlink URL, if any.
    pub fn hyperlink(&self) -> Option<&str> {
        self.hyperlink.as_deref().map(|h| h.uri.as_str())
    }

    /// The combining marks, if any.
    pub fn combining(&self) -> Option<&str> {
        self.combining.as_deref().map(|s| s.as_str())
    }
}
