// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rendering contract a host implements.
//!
//! [`TextEngine`] trait and its facets, the shared glyph and image types, and
//! the `ScreenBackend` factory. A leaf crate.

#![no_std]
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
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "std")]
mod backend;
mod cursor;
mod engine;
mod image;
pub mod tuning;

#[cfg(feature = "std")]
pub use backend::{Engine, ScreenBackend, SpawnConfig};
pub use cursor::invert_cursor_cell;
pub use engine::{
    CellPoint, Display, Geometry, GlyphBatch, Host, Input, Lifecycle, Rendering, Selection,
    SelectionKind, SelectionState, TextEngine, Theme,
};
pub use image::ImageQuad;

/// An `RGBA` color as linear `[r, g, b, a]` components in `0.0..=1.0`.
pub type Rgba = [f32; 4];
