// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The shape primitive: everything the path pipeline draws.

use glam::Vec2;

/// Which shape the path shader evaluates from the quad.
///
/// `u32`, the vertex field's type: the primitive then has no padding, and the
/// discriminants are the shader's `kind`, which the path pipeline numbers from
/// zero.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathShape {
    /// A rectangle: cell background, cursor, split divider, underline.
    Solid = 0,
    /// A rounded rectangle: the scrollbar thumb and track.
    Rounded = 1,
    /// A sine wave across the quad: the curly underline.
    Curly = 2,
}

impl PathShape {
    /// The shader's `kind` discriminant.
    #[must_use]
    pub const fn kind(self) -> u32 {
        self as u32
    }
}

/// A shape quad: no atlas, no texture, only the shader's own math.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PathPrimitive {
    /// Quad origin (top-left) in logical px.
    pub pos: Vec2,
    /// Quad dimensions (width, height) in logical px.
    pub size: Vec2,
    /// The shape's color, packed `0xRRGGBBAA`.
    pub color: u32,
    /// Which shape to draw.
    pub shape: PathShape,
    /// Draw-order page; the UI overlay gets the last page.
    pub page_index: u32,
}

impl PathPrimitive {
    /// A shape at `pos` with `size`, `color`, and `shape`.
    pub const fn new(
        pos: Vec2,
        size: Vec2,
        color: u32,
        shape: PathShape,
    ) -> Self {
        Self { pos, size, color, shape, page_index: 0 }
    }
}
