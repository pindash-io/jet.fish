// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal grid geometry and font metrics.
//!
//! Grid coordinates, margins, padding, tab stops, scroll motion and font
//! configuration.
//!
//! # Examples
//!
//! Convert between cell-grid and physical-pixel coordinates:
//!
//! ```
//! use glam::{UVec2, Vec2};
//! use jetfish_geometry::cells_to_px;
//!
//! let px = cells_to_px(UVec2::new(2, 3), Vec2::new(10.0, 20.0));
//! assert_eq!(px, Vec2::new(20.0, 60.0));
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![no_std]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
mod font;
mod geometry;
mod motion;
mod padding;
mod rect;
mod tabstops;
mod types;

pub use font::{EmojiPresentationStyle, Font};
pub use geometry::*;
pub use motion::*;
pub use padding::Padding;
pub use rect::RectExt;
pub use tabstops::TabStops;
pub use types::{CursorPos, Grid, Margins, ScrollRegion};
