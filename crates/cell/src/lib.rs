// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal grid and vt application.
//!
//! [`CellScreen`] (the vt grid) and [`CellExtend`] (the extension trait
//! hosts implement). The render-facing terminal lives in `jetfish_term`; the
//! row storage lives in `jetfish_line`.
//!
//! Every module is private; the crate exposes one flat surface.
//!
//! # Features
//!
//! The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:
//!
//! - `kitty` (enabled by default): kitty graphics protocol.
//! - `iterm2` (enabled by default): iTerm2 inline images.
//! - `sixel` (enabled by default): DEC sixel graphics.
//! - `simd` (enabled by default): SIMD parser dispatch.
//! - `hotpath`: per-call hotpath instrumentation.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]

mod cell_extend;
mod screen;

pub use cell_extend::CellExtend;
pub use screen::{CellScreen, CellState};
