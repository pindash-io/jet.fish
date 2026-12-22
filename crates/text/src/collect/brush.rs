// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Parley brush.

/// The packed sRGB color brush, `0xRRGGBBAA`, straight alpha, the screen's
/// native form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorBrush(u32);

impl ColorBrush {
    /// The white ink, the default when no color is applied.
    pub const WHITE: Self = Self(0xffff_ffff);

    /// Builds a brush from a packed `0xRRGGBBAA` color.
    #[must_use]
    pub const fn new(packed: u32) -> Self {
        Self(packed)
    }

    /// Returns the packed `0xRRGGBBAA` color.
    #[must_use]
    pub const fn packed(self) -> u32 {
        self.0
    }
}

impl Default for ColorBrush {
    #[inline]
    fn default() -> Self {
        // Opaque black, the color before any `SGR`.
        Self(0x0000_00ff)
    }
}
