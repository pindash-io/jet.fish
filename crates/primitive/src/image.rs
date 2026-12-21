// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Image quad.

use glam::{U16Vec2, Vec2};

/// An image quad, drawn `1:1` in device pixels from its own texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImagePrimitive {
    /// The quad origin, top-left in physical px.
    pub pos: Vec2,
    /// The quad dimensions, width and height, in physical px.
    pub size: Vec2,
    /// The texture origin, x and y, in texels.
    pub uv_pos: U16Vec2,
    /// The texture size, width and height, in texels.
    pub uv_size: U16Vec2,
}

impl ImagePrimitive {
    /// Creates an image quad at `pos` with `size`, sampling `uv_pos`/`uv_size`.
    #[must_use]
    pub const fn new(pos: Vec2, size: Vec2, uv_pos: U16Vec2, uv_size: U16Vec2) -> Self {
        Self { pos, size, uv_pos, uv_size }
    }
}
