// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text to GPU glyphs: `parley` shapes the line, `skrifa` measures the font,
//! `glifo` owns the glyph atlas, and `vello_cpu` rasterizes into it.
//!
//! Some key types are:
//!
//! - [`FontManager`] is the process-wide parley font database and the metrics.
//! - [`Raster`] is the glyph atlas and the drain that fills it.
//! - [`GlyphRunInfo`] is a positioned run's cell-aware metadata.
//! - [`Primitive`] is what a laid-out line becomes: glyph, image, or shape.

#![warn(missing_debug_implementations)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]

mod collect;
mod config;
mod font;
pub mod glyph;
mod primitive;
mod raster;

pub use collect::{ColorBrush, GlyphRunInfo, PositionedGlyph};
pub use font::FontManager;
pub use primitive::{
    GlyphKind, GlyphPrimitive, ImagePrimitive, PathPrimitive, PathShape,
    Primitive,
};
pub use raster::{Raster, build_runs_into};
