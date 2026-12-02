// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! OSC 8 hyperlink.

use compact_str::CompactString;

/// An OSC 8 hyperlink.
///
/// The URI plus the optional `id=` grouping parameter (used for link
/// nesting). Inline [`CompactString`]s: URIs are short.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hyperlink {
    /// The link target.
    pub uri: CompactString,
    /// The `id=` parameter, if any (groups overlapping links).
    pub id: Option<CompactString>,
}
