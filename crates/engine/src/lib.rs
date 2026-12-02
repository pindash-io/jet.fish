// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The rendering contract a host implements: the [`TextEngine`] trait and
//! its facets, the shared glyph and image types, the [`ScreenBackend`]
//! factory, and [`tuning`]. A leaf crate.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]

mod backend;
mod cursor;
mod engine;
mod image;
pub mod tuning;

pub use backend::{Engine, ScreenBackend, SpawnConfig};
pub use cursor::invert_cursor_cell;
pub use engine::{
    CellPoint, Geometry, GlyphBatch, Input, KeyEvent, Lifecycle, Rendering, Selection, TextEngine,
};
pub use image::ImageQuad;
