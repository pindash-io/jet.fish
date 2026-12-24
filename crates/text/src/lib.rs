// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Font, glyph raster, and the glyph atlas.
//!
//! - `parley`: shapes the line.
//! - `skrifa`: reads the font's metrics, bitmap tables and variation axes.
//! - `glifo`: owns the glyph atlas and its cache keys.
//! - `vello_cpu`: rasterizes a glyph into an atlas page.
//!
//! Some key types are:
//!
//! - [`FontManager`] is the process-wide parley font database and the metrics.
//! - [`Raster`] is the glyph atlas and the drain that fills it.
//! - [`GlyphRunInfo`] is a positioned run's cell-aware metadata.
//! - `jetfish_primitive::Primitive` is what a laid-out line becomes: glyph,
//!   image, or shape.
//!
//! # Features
//!
//! - `std`, enabled by default, the host-bound surface: font discovery and the
//!   shared glyph atlas. Disable for a `no_std` + `alloc` build of the
//!   glyph/font data types.
//! - `complex_scripts`: dictionary line breaking for CJK/Thai/Khmer, ~3 MB.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "std")]
mod collect;
#[cfg(feature = "std")]
mod config;
#[cfg(feature = "std")]
mod font;
mod font_info;
pub mod glyph;
#[cfg(feature = "std")]
mod raster;

#[cfg(feature = "std")]
pub use collect::{ColorBrush, GlyphRunInfo, PositionedGlyph};
#[cfg(feature = "std")]
pub use font::FontManager;
pub use font_info::FontInfo;
#[cfg(feature = "std")]
pub use raster::{Raster, build_runs_into};
