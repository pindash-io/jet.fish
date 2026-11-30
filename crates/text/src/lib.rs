// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text to GPU glyphs: `parley` shapes the line, `skrifa` measures the font,
//! `glifo` owns the glyph atlas, and `vello_cpu` rasterizes into it.
//!
//! Some key types are:
//!
//! - [`FontManager`] is the process-wide parley font database and the metrics.
//! - [`Raster`] is the glyph atlas and the drain that fills it.
//! - [`collect_glyph_runs`] turns a parley line into glyph runs.
//! - [`Primitive`] is what a laid-out line becomes: glyph, image, or shape.

#![warn(missing_debug_implementations)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]

mod collect;
mod config;
mod font;
mod glyph;
mod line_text;
mod primitive;
mod raster;

pub use collect::{
    ColorBrush, GlyphRunInfo, PositionedGlyph, collect_glyph_runs,
};
pub use font::FontManager;
pub use line_text::{SpanMap, text_line_ranges};
pub use primitive::{
    GlyphKind, GlyphPrimitive, ImagePrimitive, PathPrimitive, PathShape,
    Primitive,
};
pub use raster::{
    Raster, build_runs_into, prewarm_ascii_glyphs,
    rasterize_and_build_gpu_glyphs, rasterize_and_build_gpu_glyphs_into,
};
