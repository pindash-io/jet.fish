// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The image primitive: a quad into the dedicated image texture.

use glam::{U16Vec2, Vec2};

/// An image quad. Sixel / kitty / iTerm2 images live in their own texture, not
/// the glyph atlas, and are drawn 1:1 in device pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ImagePrimitive {
    /// Quad origin (top-left) in logical px.
    pub pos: Vec2,
    /// Quad dimensions (width, height) in logical px.
    pub size: Vec2,
    /// Texture origin (x, y) in texels.
    pub uv_pos: U16Vec2,
    /// Texture size (width, height) in texels.
    pub uv_size: U16Vec2,
}

impl ImagePrimitive {
    /// An image quad sampling `uv` at `pos`.
    pub const fn new(
        pos: Vec2,
        size: Vec2,
        uv_pos: U16Vec2,
        uv_size: U16Vec2,
    ) -> Self {
        Self { pos, size, uv_pos, uv_size }
    }
}
