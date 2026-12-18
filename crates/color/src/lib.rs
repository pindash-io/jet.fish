// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal color system, palette and theme.
//!
//! Provides the dynamic [`Palette`], the base16/xterm color tables, the
//! [color256 CIELAB generation], the shared [`Theme`], and palette resolution.
//!
//! # Examples
//!
//! The baked tables are packed as `0xRRGGBBAA`:
//!
//! ```
//! use jetfish_color::{base16_palette, standard_xterm_extended};
//!
//! let base16 = base16_palette();
//! let xterm = standard_xterm_extended();
//! assert_eq!(base16.len(), 16);
//! assert_eq!(xterm.len(), 240);
//! ```
//!
//! [color256 CIELAB generation]: <https://gist.github.com/jake-stewart/0a8ea46159a7da2c808e5be2177e1783>

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal color math truncates channel/cell values where the range is known-safe"
)]
#![no_std]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;

pub mod base16;
mod cielab;
mod color;
mod palette;
mod theme;

pub use base16::{DEFAULT_BG, DEFAULT_FG, base16_palette};
pub use cielab::Cielab;
pub use color::{generate_256_palette, standard_xterm_extended};
pub use palette::{DEFAULT_PALETTE, DefaultColors, Palette};
pub use theme::{Defaults, Highlight, Theme, color_scheme};
