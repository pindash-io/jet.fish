// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal cell grid and `VT` application.
//!
//! [`CellScreen`] is the `VT` grid, [`CellExt`] the host's extension state.
//! Rows live in `jetfish_line`, the render side in `jetfish_term`.
//!
//! Every module is private. The crate exposes one flat surface.
//!
//! # Examples
//!
//! Feed a few bytes through a `vtty` parser into a fresh [`CellScreen`]:
//!
//! ```
//! use jetfish_cell::CellScreen;
//! use jetfish_geometry::Grid;
//! use vtty::Parser;
//!
//! let mut screen = CellScreen::new(Grid::new(80, 24));
//! let mut parser = Parser::new();
//! parser.advance(&mut screen, b"hello\r\n");
//! screen.flush();
//! assert_eq!(screen.line_text(0), "hello");
//! ```
//!
//! # Control sequences
//!
//! The erase and edit commands the comments refer to by name:
//!
//! | Command | Sequence | Meaning |
//! |---|---|---|
//! | `EL` | `CSI Ps K` | Erase in line |
//! | `ED` | `CSI Ps J` | Erase in display |
//! | `ECH` | `CSI Ps X` | Erase character |
//! | `DECSEL` | `CSI ? Ps K` | Selective erase in line |
//! | `DECSED` | `CSI ? Ps J` | Selective erase in display |
//! | `ICH` | `CSI Ps @` | Insert character |
//! | `DCH` | `CSI Ps P` | Delete character |
//! | `IL` | `CSI Ps L` | Insert line |
//! | `DL` | `CSI Ps M` | Delete line |
//! | `DECFRA` | `CSI Pt;Pl;Pb;Pr $ x` | Fill rectangle |
//! | `DECCARA` | `CSI Pt;Pl;Pb;Pr $ r` | Change rectangle attributes |
//! | `DECRARA` | `CSI Pt;Pl;Pb;Pr $ t` | Reverse rectangle attributes |
//!
//! # Features
//!
//! - `kitty`, enabled by default, kitty graphics protocol.
//! - `iterm2`, enabled by default, iTerm2 inline images.
//! - `sixel`, enabled by default, `DEC` sixel graphics.
//! - `simd`, enabled by default, SIMD parser dispatch.
//! - `hotpath`: per-call hotpath instrumentation.

#![no_std]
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
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;

#[cfg(any(test, feature = "hotpath"))]
extern crate std;

mod cell_ext;
mod screen;

pub use cell_ext::CellExt;
pub use jetfish_shell::TerminalInfo;
pub use screen::{CellScreen, CellState};
