// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `ESC` charset-designation marker, `( ) * +`.

/// An `ESC` charset-designation marker, per [`ECMA-35`].
///
/// - `(` designates G0.
/// - `)` designates G1.
/// - `*` designates G2.
/// - `+` designates G3.
///
/// [`ECMA-35`]: https://ecma-international.org/wp-content/uploads/ecma-35_6th_edition_december_1994.pdf
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharsetMarker {
    /// The `(` marker.
    LeftParen,
    /// The `)` marker.
    RightParen,
    /// The `*` marker.
    Star,
    /// The `+` marker.
    Plus,
}

impl CharsetMarker {
    /// Returns the marker for a byte, or `None`.
    #[must_use]
    #[inline]
    pub const fn parse(byte: u8) -> Option<Self> {
        if byte < b'(' || byte > b'+' {
            return None;
        }
        // The markers are `0x28`..=`0x2b`, the low 2 bits are the index.
        Some(Self::from_index((byte & 0b11) as usize))
    }

    /// Returns the marker byte.
    #[must_use]
    #[inline]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::LeftParen => b'(',
            Self::RightParen => b')',
            Self::Star => b'*',
            Self::Plus => b'+',
        }
    }

    /// Returns the G-set index, `0..=3`.
    #[must_use]
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::LeftParen => 0,
            Self::RightParen => 1,
            Self::Star => 2,
            Self::Plus => 3,
        }
    }

    /// Returns the marker for a g-set index, `0..=3`.
    #[must_use]
    #[inline]
    pub const fn from_index(index: usize) -> Self {
        match index {
            0 => Self::LeftParen,
            1 => Self::RightParen,
            2 => Self::Star,
            _ => Self::Plus,
        }
    }
}
