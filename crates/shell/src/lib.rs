// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Main and alternate buffer shell.
//!
//! [`Screen`] over [`ScreenShared`], embedded by `jetfish_cell`'s
//! `CellScreen`.
//!
//! The shell is `no_std` + `alloc`; the image features imply `std`.
//!
//! # Features
//!
//! - `kitty`, enabled by default, kitty graphics protocol.
//! - `iterm2`, enabled by default, iTerm2 inline images.
//! - `sixel`, enabled by default, DEC sixel graphics.
//! - `simd`, enabled by default, SIMD parser dispatch.
//! - `std`, enabled by default, the decoded terminal images.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod input_state;
pub use input_state::{KittyKeyboard, Mouse};

mod buffer;
pub use buffer::BufferState;

mod screen;
pub use screen::{Screen, State, TermInput};

mod poll;
pub use poll::PollSignals;

mod shared;
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
pub use shared::ImageState;
pub use shared::{Clipboard, ScreenShared, TerminalInfo, WindowTitle};

mod term;
pub use term::DEFAULT_FLAGS;
