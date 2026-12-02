// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The parley brush.

/// A packed sRGB color brush (`0xRRGGBBAA`, straight alpha).
///
/// The screen's native form, so a span carries the value it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorBrush(u32);

impl ColorBrush {
    /// White ink: the layout default where no color is applied.
    pub const WHITE: Self = Self(0xFFFF_FFFF);

    /// Builds a brush from a packed `0xRRGGBBAA` color.
    pub const fn new(packed: u32) -> Self {
        Self(packed)
    }

    /// The packed `0xRRGGBBAA` color.
    pub const fn packed(self) -> u32 {
        self.0
    }
}

impl Default for ColorBrush {
    fn default() -> Self {
        // Opaque black, the span color before any SGR.
        Self(0x0000_00FF)
    }
}
