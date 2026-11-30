// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The rendering contract between the screens and the window: the
//! [`TextEngine`] trait and its facets, the shared glyph and image types, the
//! [`ScreenBackend`] factory, and [`tuning`]. A leaf crate.

#![warn(missing_debug_implementations)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]

pub mod backend;
pub mod cursor;
pub mod engine;
pub mod image;
pub mod tuning;

pub use backend::{Engine, ScreenBackend, SpawnConfig};
pub use cursor::invert_cursor_cell;
pub use engine::{
    CellPoint, Geometry, GlyphKind, GlyphPrimitive, ImagePrimitive, Input,
    KeyEvent, Lifecycle, PathPrimitive, PathShape, Primitive, Rendering,
    Selection, TextEngine,
};
pub use image::ImageQuad;
