// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window settings.
//!
//! [`Window`] section, opacity and the padding between the edge and
//! the grid.

use jetfish_geometry::Padding;

/// The window section.
///
/// Holds the opacity and the padding between the edge and the grid.
#[derive(Debug)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Window {
    /// The opacity (0.0..=1.0).
    pub opacity: f32,
    /// The gap between the window edge and the text grid (logical px).
    pub padding: Padding,
}

impl Default for Window {
    #[inline]
    fn default() -> Self {
        Self { opacity: 1.0, padding: Padding::default() }
    }
}
