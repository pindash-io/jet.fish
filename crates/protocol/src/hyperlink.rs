// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC 8` hyperlink.

use compact_str::CompactString;

/// An `OSC 8` link target.
///
/// Holds the URI and the optional `id=` parameter that groups nested links.
/// The strings are inline [`CompactString`]s, since a URI is short.
///
/// # Examples
///
/// ```
/// use jetfish_protocol::Hyperlink;
///
/// let link = Hyperlink { uri: "https://example.com".into(), id: None };
/// assert_eq!(link.uri.as_str(), "https://example.com");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hyperlink {
    /// The link target.
    pub uri: CompactString,
    /// The `id=` parameter, if any, which groups overlapping links.
    pub id: Option<CompactString>,
}
