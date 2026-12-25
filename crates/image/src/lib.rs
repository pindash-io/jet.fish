// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Sixel, kitty graphics, and iTerm2 inline image decoders.
//!
//! Decoding only: the parsers turn terminal image payloads into `RGBA` pixel
//! buffers, and the host owns rasterization.
//!
//! # Features
//!
//! - `kitty`, default, the kitty graphics protocol, `DCS q` / `APC _G`,
//!   implies `std` and the lightweight `PNG` decoder.
//! - `iterm2`, default, iTerm2 inline images, `OSC 1337;File=...`, implies
//!   `std` and the lightweight `PNG` decoder.
//! - `sixel`, default, DEC sixel graphics, `DCS q`.
//! - `simple`, default, a SIMD box resize, implies `std`.
//! - `png`/`jpeg`/`gif`/`webp`: format decoders through the `image` crate,
//!   each implies `std` and the `format` meta-feature.
//! - `format`, the `image`-crate format backend, implied by
//!   `png`/`jpeg`/`gif`/`webp`.
//! - `std`, default, the standard library, required by `simple`, `kitty`,
//!   `iterm2`, and the format features.
//!
//! The `kitty` and `iterm2` protocols decode `PNG` through the lightweight
//! `png`-crate decoder, or the `image`-crate format backend when a
//! `png`/`jpeg`/`gif`/`webp` feature is enabled.
//!
//! # Examples
//!
//! Parse an iTerm2 inline image:
//!
//! ```
//! use jetfish_image::iterm2::parse;
//!
//! let body: [&[u8]; 1] = [b"File=inline=1:AAAA"];
//! let img = parse(&body).unwrap();
//! assert_eq!(img.bytes, vec![0, 0, 0]);
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![allow(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![allow(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]
#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;

#[cfg(feature = "iterm2")]
#[cfg_attr(docsrs, doc(cfg(feature = "iterm2")))]
pub mod iterm2;
#[cfg(feature = "kitty")]
#[cfg_attr(docsrs, doc(cfg(feature = "kitty")))]
pub mod kitty;
#[cfg(feature = "format")]
#[cfg_attr(docsrs, doc(cfg(feature = "format")))]
pub mod resize;
#[cfg(feature = "simple")]
#[cfg_attr(docsrs, doc(cfg(feature = "simple")))]
pub mod simple;
#[cfg(feature = "sixel")]
#[cfg_attr(docsrs, doc(cfg(feature = "sixel")))]
pub mod sixel;

mod parser;
#[cfg(any(feature = "simple", feature = "format"))]
mod utils;

/// The maximum kitty-graphics/Sixel payload, 64 MiB.
pub const MAX_IMAGE_PAYLOAD: usize = 64 * 1024 * 1024;

#[cfg(any(feature = "kitty", feature = "iterm2"))]
mod decode;
pub use parser::{
    Image, ImageCtx, ImageKind, ImageParser, ImageParsers, ParseOutcome, ParsedImage,
    VirtualPlacement,
};
