// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window padding.
//!
//! Gap between the window edge and the text grid.

/// The four window paddings, in logical pixels.
///
/// # Examples
///
/// ```
/// use jetfish_geometry::Padding;
///
/// let padding = Padding { top: 4.0, right: 8.0, bottom: 4.0, left: 8.0 };
/// assert_eq!(padding.left, 8.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Padding {
    /// The top padding in logical pixels.
    pub top: f32,
    /// The right padding in logical pixels.
    pub right: f32,
    /// The bottom padding in logical pixels.
    pub bottom: f32,
    /// The left padding in logical pixels.
    pub left: f32,
}

impl Padding {
    /// The zero padding on every side.
    pub const ZERO: Self = Self { top: 0.0, right: 0.0, bottom: 0.0, left: 0.0 };

    /// Returns the padding with each side clamped to non-negative.
    #[must_use]
    pub const fn clamped(self) -> Self {
        Self {
            top: self.top.max(0.0),
            right: self.right.max(0.0),
            bottom: self.bottom.max(0.0),
            left: self.left.max(0.0),
        }
    }
}

impl Default for Padding {
    #[inline]
    fn default() -> Self {
        Self { top: 10.0, right: 10.0, bottom: 10.0, left: 10.0 }
    }
}
