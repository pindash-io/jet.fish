// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell geometry for the terminal grid, covering margins, padding, tab stops
//! and font configuration.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![no_std]

mod font;
mod geometry;
mod padding;
mod tabstops;
mod types;

pub use font::Font;
pub use geometry::*;
pub use padding::Padding;
pub use tabstops::TabStops;
pub use types::{CursorPos, Grid, Margins, ScrollRegion};
