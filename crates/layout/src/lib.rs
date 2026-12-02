// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text layout integration built on Parley, providing the layout builders and
//! the cell render passes that turn a layout into primitives.
//!
//! Builds the per-line parley layouts and produces the cell backgrounds, glyph
//! colors, and SGR decorations.

#![forbid(unsafe_code)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]
mod build;
mod cells;
mod collect;
mod geometry;
mod line_text;
mod raster;

pub use build::{build_line_layout, ligature_pair};
pub use cells::{CellBgQuad, CellView};
pub use collect::collect_glyph_runs;
pub use geometry::{cells_for_extent, visible_range_for};
pub use line_text::SpanMap;
pub use raster::{
    prewarm_ascii_glyphs, rasterize_and_build_gpu_glyphs, rasterize_and_build_gpu_glyphs_into,
};
