// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! GPU draw primitives for glyphs, images and shapes.
//!
//! Each is a quad, discriminated by the pipeline that draws it.
//!
//! # Examples
//!
//! Build cursor and scrollbar shapes:
//!
//! ```
//! use jetfish_primitive::Primitive;
//!
//! let cursor = Primitive::solid(0.0, 0.0, 10.0, 20.0, 0xff0000ff);
//! core::assert_matches!(cursor, Primitive::Path(_));
//! let thumb = Primitive::rounded(0.0, 0.0, 6.0, 30.0, 0xffffffff);
//! core::assert_matches!(thumb, Primitive::Path(_));
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![no_std]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]

use glam::Vec2;

mod glyph;
mod image;
mod path;

pub use glyph::{GlyphKind, GlyphPrimitive};
pub use image::ImagePrimitive;
pub use path::{PathPrimitive, PathShape};

/// The draw-order page for cursor quads.
///
/// Above the selection, below the glyphs.
pub const CURSOR_PAGE: u32 = u32::MAX - 1;

/// A draw command, discriminated by the pipeline that draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Primitive {
    /// Atlas-sampled glyph.
    Glyph(GlyphPrimitive),
    /// Image quad.
    Image(ImagePrimitive),
    /// Shape drawn by the path shader.
    Path(PathPrimitive),
}

impl Primitive {
    /// A solid rectangle.
    ///
    /// For a cursor block or bar, a cell background, or a split divider.
    #[must_use]
    pub const fn solid(x: f32, y: f32, w: f32, h: f32, color: u32) -> Self {
        Self::shape(x, y, w, h, color, PathShape::Solid)
    }

    /// A rounded rectangle, for the scrollbar thumb and track.
    #[must_use]
    pub const fn rounded(x: f32, y: f32, w: f32, h: f32, color: u32) -> Self {
        Self::shape(x, y, w, h, color, PathShape::Rounded)
    }

    /// A curly-underline wave.
    ///
    /// The path shader computes its SDF over this box.
    #[must_use]
    pub const fn curly(x: f32, y: f32, w: f32, h: f32, color: u32) -> Self {
        Self::shape(x, y, w, h, color, PathShape::Curly)
    }

    /// Creates a shape quad at `(x, y)` of `(w, h)` in `color`.
    ///
    /// Drawn as `shape`.
    #[must_use]
    pub const fn shape(x: f32, y: f32, w: f32, h: f32, color: u32, shape: PathShape) -> Self {
        Self::Path(PathPrimitive::new(Vec2::new(x, y), Vec2::new(w, h), color, shape))
    }

    /// Returns the quad origin, top-left in physical px.
    #[must_use]
    pub const fn pos(&self) -> Vec2 {
        match self {
            Self::Glyph(g) => g.pos,
            Self::Image(i) => i.pos,
            Self::Path(p) => p.pos,
        }
    }

    /// Returns the quad dimensions, width and height, in physical px.
    #[must_use]
    pub const fn size(&self) -> Vec2 {
        match self {
            Self::Glyph(g) => g.size,
            Self::Image(i) => i.size,
            Self::Path(p) => p.size,
        }
    }

    /// Moves the quad origin.
    pub fn set_pos(&mut self, pos: Vec2) {
        match self {
            Self::Glyph(g) => g.pos = pos,
            Self::Image(i) => i.pos = pos,
            Self::Path(p) => p.pos = pos,
        }
    }

    /// Resizes the quad.
    pub fn set_size(&mut self, size: Vec2) {
        match self {
            Self::Glyph(g) => g.size = size,
            Self::Image(i) => i.size = size,
            Self::Path(p) => p.size = size,
        }
    }

    /// The draw-order page.
    #[must_use]
    pub const fn page(&self) -> u32 {
        match self {
            Self::Glyph(g) => g.page_index,
            Self::Path(p) => p.page_index,
            Self::Image(_) => 0,
        }
    }

    /// Moves this primitive to `page`, the UI overlay gets the last page.
    pub fn set_page(&mut self, page: u32) {
        match self {
            Self::Glyph(g) => g.page_index = page,
            Self::Path(p) => p.page_index = page,
            Self::Image(_) => {}
        }
    }

    /// Returns the glyph, when this primitive draws one.
    #[must_use]
    pub const fn glyph(&self) -> Option<&GlyphPrimitive> {
        match self {
            Self::Glyph(g) => Some(g),
            _ => None,
        }
    }

    /// Returns the glyph, mutably.
    pub const fn glyph_mut(&mut self) -> Option<&mut GlyphPrimitive> {
        match self {
            Self::Glyph(g) => Some(g),
            _ => None,
        }
    }

    /// Returns the path shape, when this primitive draws one.
    #[must_use]
    pub const fn path(&self) -> Option<&PathPrimitive> {
        match self {
            Self::Path(p) => Some(p),
            _ => None,
        }
    }

    /// Returns the image, when this primitive draws one.
    #[must_use]
    pub const fn image(&self) -> Option<&ImagePrimitive> {
        match self {
            Self::Image(i) => Some(i),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use core::mem::size_of;

    use glam::U16Vec2;

    use super::*;

    /// `shaders/glyph.wesl` branches on `kind`.
    ///
    /// 0 samples the atlas alpha, any other value passes `RGBA` through. The
    /// enum is `repr(u32)` because the value rides in a vertex field.
    #[test]
    fn glyph_kind_matches_the_shader() {
        assert_eq!(GlyphKind::Outline as u32, 0);
        assert_eq!(GlyphKind::Colr as u32, 1);
        assert_eq!(GlyphKind::Bitmap as u32, 2);
        assert_eq!(size_of::<GlyphKind>(), 4, "the vertex field is one u32");

        // Bitmap rasterizes to the same straight-alpha `RGBA` as `Colr`, so the
        // shader takes the same branch for both.
        assert_eq!(GlyphKind::Outline.kind(), 0);
        assert_eq!(GlyphKind::Colr.kind(), 1);
        assert_eq!(GlyphKind::Bitmap.kind(), 1);
    }

    /// `shaders/path.wesl` has one branch per shape.
    ///
    /// The discriminants are the `kind` it matches on.
    #[test]
    fn path_shape_matches_the_shader() {
        assert_eq!(PathShape::Solid.kind(), 0);
        assert_eq!(PathShape::Rounded.kind(), 1);
        assert_eq!(PathShape::Curly.kind(), 2);
        assert_eq!(size_of::<PathShape>(), 4);
    }

    #[test]
    fn the_constructors_pick_the_shape_and_page_zero() {
        for (prim, want) in [
            (Primitive::solid(0.0, 0.0, 1.0, 1.0, 0), PathShape::Solid),
            (Primitive::rounded(0.0, 0.0, 1.0, 1.0, 0), PathShape::Rounded),
            (Primitive::curly(0.0, 0.0, 1.0, 1.0, 0), PathShape::Curly),
        ] {
            match prim {
                Primitive::Path(p) => {
                    assert_eq!(p.shape, want);
                    assert_eq!(p.page_index, 0, "shapes start under the text");
                }
                other => panic!("expected a path quad, got {other:?}"),
            }
        }
    }

    #[test]
    fn the_page_round_trips_and_images_stay_on_zero() {
        let mut path = Primitive::solid(0.0, 0.0, 1.0, 1.0, 0);
        path.set_page(CURSOR_PAGE);
        assert_eq!(path.page(), CURSOR_PAGE);

        let mut image = Primitive::Image(ImagePrimitive::new(
            Vec2::ZERO,
            Vec2::ONE,
            U16Vec2::default(),
            U16Vec2::default(),
        ));
        assert_eq!(image.page(), 0);
        image.set_page(3);
        assert_eq!(image.page(), 0, "images have no page field to set");
    }
}
