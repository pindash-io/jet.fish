// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shape quad.

use glam::Vec2;

/// The shape the path shader evaluates.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathShape {
    /// Rectangle, cell background, cursor, split divider, underline.
    Solid = 0,
    /// Rounded rectangle, the scrollbar thumb and track.
    Rounded = 1,
    /// Sine wave across the quad, the curly underline.
    Curly = 2,
}

impl PathShape {
    /// Returns the shader's `kind` discriminant.
    #[must_use]
    pub const fn kind(self) -> u32 {
        self as u32
    }
}

/// A shape quad drawn by the path shader, with no atlas or texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathPrimitive {
    /// The quad origin, top-left in physical px.
    pub pos: Vec2,
    /// The quad dimensions, width and height, in physical px.
    pub size: Vec2,
    /// The shape's color, packed `0xRRGGBBAA`.
    pub color: u32,
    /// The shape to draw.
    pub shape: PathShape,
    /// The draw-order page. The UI overlay gets the last page.
    pub page_index: u32,
}

impl PathPrimitive {
    /// Creates a `size` quad at `pos` in `color`, drawn as `shape`, on page 0.
    #[must_use]
    pub const fn new(pos: Vec2, size: Vec2, color: u32, shape: PathShape) -> Self {
        Self { pos, size, color, shape, page_index: 0 }
    }
}
