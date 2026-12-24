// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Parley layout builders, run collection, raster orchestration.
//!
//! Builds the per-line parley layouts, collects their cell-aware runs, and
//! orchestrates glyph rasterization.
//!
//! # Examples
//!
//! [`ligature_pair`] reports whether two adjacent cells form a programming
//! ligature:
//!
//! ```
//! use jetfish_layout::ligature_pair;
//!
//! assert!(ligature_pair('=', '>'));
//! assert!(!ligature_pair('a', 'b'));
//! ```

#![forbid(unsafe_code)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
mod build;
pub mod cache;
mod collect;
mod geometry;
pub mod helpers;
mod ligature;
mod line_text;
mod raster;
pub mod shaping;

pub use build::build_line_layout;
pub use cache::{LayoutCache, LayoutKey, LineGlyphs, LineShape};
pub use collect::collect_glyph_runs;
pub use geometry::{cells_for_extent, visible_range_for};
pub use ligature::{extract_ligature_pairs, ligature_pair, register_ligature_pairs};
pub use line_text::SpanMap;
pub use raster::{
    prewarm_ascii_glyphs, rasterize_and_build_gpu_glyphs, rasterize_and_build_gpu_glyphs_into,
};
pub use shaping::{RenderScratch, ShapingState};
