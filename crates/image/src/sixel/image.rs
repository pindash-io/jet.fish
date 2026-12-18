// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The decoded sixel image type.

use alloc::vec::Vec;

/// A decoded sixel image.
#[derive(Debug, Clone)]
pub struct SixelImage {
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// The pixel aspect ratio numerator (`Pan` from the `"` raster attribute).
    pub aspect_x: u16,
    /// The pixel aspect ratio denominator (`Pad` from the `"` raster attribute).
    pub aspect_y: u16,
    /// The rGBA pixels (`width × height × 4` bytes); α=0 for undrawn
    /// (transparent) pixels, α=255 for drawn ones.
    pub pixels: Vec<u8>,
}
