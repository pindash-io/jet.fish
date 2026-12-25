// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shape quad.

use glam::Vec2;
use vtty_core::UnderlineStyle;

/// The shape the path shader evaluates.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathShape {
    /// Rectangle, cell background, cursor, split divider, strikethrough, overline.
    Solid = 0,
    /// Rounded rectangle, the scrollbar thumb and track.
    Rounded = 1,
    /// An underline; `Curly` maps to the sine shader, the rest to a rect.
    Underline(UnderlineStyle),
}

impl PathShape {
    /// Returns the shader's `kind` discriminant: 0 rect, 1 rounded, 2 curly.
    #[must_use]
    pub const fn kind(self) -> u32 {
        match self {
            Self::Solid => 0,
            Self::Rounded => 1,
            Self::Underline(UnderlineStyle::Curly) => 2,
            Self::Underline(_) => 0,
        }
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
    /// The draw-order page.
    pub page_index: u32,
}

impl PathPrimitive {
    /// Creates a `size` quad at `pos` in `color`, drawn as `shape`, on page 0.
    #[must_use]
    pub const fn new(pos: Vec2, size: Vec2, color: u32, shape: PathShape) -> Self {
        Self { pos, size, color, shape, page_index: 0 }
    }
}
