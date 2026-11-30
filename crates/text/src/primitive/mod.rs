// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! GPU-ready draw primitives: the contract between the layout layer and the
//! GPU pipelines. Lives here so rendering never depends on the window layer.
//!
//! Three primitives, one per pipeline: [`GlyphPrimitive`] samples the glyph
//! atlas, [`ImagePrimitive`] samples the image texture, and
//! [`PathPrimitive`] is pure shape math. [`Primitive`] keeps them in one
//! list so z-order (the page order) survives to the GPU.

mod glyph;
mod image;
mod path;

pub use glyph::{GlyphKind, GlyphPrimitive};
pub use image::ImagePrimitive;
pub use path::{PathPrimitive, PathShape};

use glam::Vec2;

/// One draw primitive, discriminated by the pipeline that draws it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Primitive {
    /// An atlas-sampled glyph.
    Glyph(GlyphPrimitive),
    /// An image-texture quad.
    Image(ImagePrimitive),
    /// A shape drawn by the path pipeline.
    Path(PathPrimitive),
}

impl Primitive {
    /// A solid rectangle: cursor block/bar, cell background, split divider.
    pub const fn solid(x: f32, y: f32, w: f32, h: f32, color: u32) -> Self {
        Self::shape(x, y, w, h, color, PathShape::Solid)
    }

    /// A rounded rectangle: the scrollbar thumb and track.
    pub const fn rounded(x: f32, y: f32, w: f32, h: f32, color: u32) -> Self {
        Self::shape(x, y, w, h, color, PathShape::Rounded)
    }

    /// A curly-underline wave: the path shader computes the sine SDF over this
    /// bounding box.
    pub const fn curly(x: f32, y: f32, w: f32, h: f32, color: u32) -> Self {
        Self::shape(x, y, w, h, color, PathShape::Curly)
    }

    /// A shape quad at `(x, y)` with `(w, h)`, `color`, and `shape`.
    pub const fn shape(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: u32,
        shape: PathShape,
    ) -> Self {
        Self::Path(PathPrimitive::new(
            Vec2::new(x, y),
            Vec2::new(w, h),
            color,
            shape,
        ))
    }

    /// Quad origin (top-left) in logical px.
    #[must_use]
    pub const fn pos(&self) -> Vec2 {
        match self {
            Self::Glyph(g) => g.pos,
            Self::Image(i) => i.pos,
            Self::Path(p) => p.pos,
        }
    }

    /// Quad dimensions (width, height) in logical px.
    #[must_use]
    pub const fn size(&self) -> Vec2 {
        match self {
            Self::Glyph(g) => g.size,
            Self::Image(i) => i.size,
            Self::Path(p) => p.size,
        }
    }

    /// Move the quad origin (the culling pass offsets into surface coords).
    pub fn set_pos(&mut self, pos: Vec2) {
        match self {
            Self::Glyph(g) => g.pos = pos,
            Self::Image(i) => i.pos = pos,
            Self::Path(p) => p.pos = pos,
        }
    }

    /// Resize the quad (the culling pass clips it to the inner area).
    pub fn set_size(&mut self, size: Vec2) {
        match self {
            Self::Glyph(g) => g.size = size,
            Self::Image(i) => i.size = size,
            Self::Path(p) => p.size = size,
        }
    }

    /// The draw-order page: glyph pages come first, then the synthetic UI
    /// overlay page. Shapes in page 0 draw under the text.
    #[must_use]
    pub const fn page(&self) -> u32 {
        match self {
            Self::Glyph(g) => g.page_index,
            Self::Path(p) => p.page_index,
            Self::Image(_) => 0,
        }
    }

    /// Move this primitive to `page` (the UI overlay gets the last page).
    pub fn set_page(&mut self, page: u32) {
        match self {
            Self::Glyph(g) => g.page_index = page,
            Self::Path(p) => p.page_index = page,
            Self::Image(_) => {}
        }
    }

    /// The glyph, when this primitive draws one.
    #[must_use]
    pub const fn glyph(&self) -> Option<&GlyphPrimitive> {
        match self {
            Self::Glyph(g) => Some(g),
            _ => None,
        }
    }

    /// The glyph, mutably: the cursor and selection passes paint the cell
    /// background behind a glyph.
    pub const fn glyph_mut(&mut self) -> Option<&mut GlyphPrimitive> {
        match self {
            Self::Glyph(g) => Some(g),
            _ => None,
        }
    }

    /// The path shape, when this primitive draws one.
    #[must_use]
    pub const fn path(&self) -> Option<&PathPrimitive> {
        match self {
            Self::Path(p) => Some(p),
            _ => None,
        }
    }

    /// The image, when this primitive draws one.
    #[must_use]
    pub const fn image(&self) -> Option<&ImagePrimitive> {
        match self {
            Self::Image(i) => Some(i),
            _ => None,
        }
    }
}
