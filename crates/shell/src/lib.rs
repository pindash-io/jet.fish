// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Main and alternate buffer shell.
//!
//! [`Screen`] over [`ScreenShared`], embedded by `jetfish_cell`'s
//! `CellScreen`.
//!
//! # Features
//!
//! The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:
//!
//! - `kitty` (enabled by default), `iterm2` (enabled by default), `sixel`
//!   (enabled by default): image protocol forwarding.
//! - `simd` (enabled by default): SIMD parser dispatch.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]

mod input_state;
pub use input_state::{KittyKeyboard, Mouse};

mod buffer;
pub use buffer::BufferState;

mod screen;
pub use screen::{Screen, State, TermInput};

mod shared;
pub use shared::{Clipboard, ImageState, ScreenShared, WindowTitle};

mod term;
pub use term::DEFAULT_FLAGS;
