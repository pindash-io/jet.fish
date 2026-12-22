// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Heap-allocated rare data for a cell. Hyperlink URL, `OSC 8` and combining
//! marks, zero-width grapheme continuations.

use alloc::sync::Arc;

use compact_str::CompactString;
use jetfish_protocol::Hyperlink;

/// The cell's hyperlink URL, `OSC 8` and combining marks, zero-width grapheme
/// continuations, owned by the line's extras table rather than by the cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellExtra {
    /// The `OSC 8` hyperlink, shared by the cells in a link.
    pub hyperlink: Option<Arc<Hyperlink>>,
    /// The zero-width combining marks, grapheme continuations.
    pub combining: Option<Arc<CompactString>>,
    /// The first combining mark's style id, recorded when it differs from the
    /// base's; a `space + mark + mark` promotion hands it back.
    pub mark_style: Option<u16>,
}

impl CellExtra {
    /// Returns the hyperlink URL, if any.
    #[must_use]
    pub fn hyperlink(&self) -> Option<&str> {
        self.hyperlink.as_deref().map(|h| h.uri.as_str())
    }

    /// Returns the combining marks, if any.
    #[must_use]
    pub fn combining(&self) -> Option<&str> {
        self.combining.as_deref().map(|s| s.as_str())
    }
}
