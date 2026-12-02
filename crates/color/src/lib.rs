// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal color system.
//!
//! The dynamic [`Palette`], base16/xterm tables, [color256 CIELAB
//! generation], the shared [`Theme`], and SGR resolution.
//!
//! [color256 CIELAB generation]: <https://gist.github.com/jake-stewart/0a8ea46159a7da2c808e5be2177e1783>

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal color math truncates channel/cell values where the range is known-safe"
)]
#![no_std]

extern crate alloc;

pub mod base16;
mod cielab;
mod color;
mod resolve;
mod state;
mod theme;

pub use base16::base16_palette;
pub use base16::{DEFAULT_BG, DEFAULT_FG};
pub use cielab::Cielab;
pub use color::{generate_256_palette, standard_xterm_extended};
pub use resolve::{resolve_colors, resolve_packed, resolve_rgba};
pub use state::{DefaultColors, Palette};
pub use theme::{Defaults, Highlight, Theme, color_scheme};
