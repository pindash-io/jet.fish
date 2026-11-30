// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Parley layout builders, cell render passes, and the page-based scrollback
//! cache.
//!
//! Builds the whole-window and per-line parley layouts, produces the cell
//! backgrounds, glyph colors, and SGR DECORATIONS, and caches the scrollback
//! line layouts by page.

#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![expect(
    missing_docs,
    reason = "Terminal state fields are self-documenting; the public API is documented at the item level"
)]
#![expect(
    missing_debug_implementations,
    reason = "Terminal state structs are large and Debug is not needed"
)]

mod build;
mod cells;
mod collect;
mod fetch;
mod geometry;
mod line;
mod line_text;
pub mod pages;
mod raster;

pub use build::{build_line_layout, build_window_layout, ligature_pair};
pub use cells::{CellBgQuad, CellView};
pub use collect::collect_glyph_runs;
pub use fetch::{fetch_lines_range, line_text_abs};
pub use geometry::{
    CursorRects, LineRange, cells_for_extent, cursor_cell,
    cursor_pos_in_layout, cursor_shape, resolve_cursor_pos, visible_range_for,
};
pub use line::{CellBg, Line};
pub use line_text::SpanMap;
pub use pages::{Page, PageList};
pub use raster::{
    prewarm_ascii_glyphs, rasterize_and_build_gpu_glyphs,
    rasterize_and_build_gpu_glyphs_into,
};
