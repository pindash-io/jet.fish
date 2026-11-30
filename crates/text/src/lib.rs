// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text to GPU glyphs: parley layout collection, `vello_cpu` rasterization,
//! and the shared glyph atlas.
//!
//! Every module is private; the crate exposes one flat surface, so a consumer
//! never names a module path.
//!
//! - `collect`: parley lines to positioned glyph runs.
//! - `config`: the atlas size and the emoji cell inset.
//! - `font`: `FontManager`, the process-wide parley `FontContext`, and the
//!   terminal font stack.
//! - `glyph`: the glyph-fit math and the atlas cache keys.
//! - `line_text`: char boundaries, line ranges, and the span remap.
//! - `primitive`: the three GPU primitives (glyph, image, path shape).
//! - `raster`: the shared `Raster` state, the drain, and the quad build.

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
