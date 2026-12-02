// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Image protocol decoders.
//!
//! Kitty graphics (`DCS q` / `APC _G`), DEC sixel, and iTerm2 inline images. Decoding
//! only; the host owns rasterization.
//!
//! # Features
//!
//! The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:
//!
//! - `kitty` (enabled by default): kitty graphics protocol.
//! - `iterm2` (enabled by default): iTerm2 inline images.
//! - `sixel` (enabled by default): DEC sixel graphics.
//! - `simple` (enabled by default): lightweight PNG decoder.
//! - `png`/`jpeg`/`gif`/`webp`: format decoders through the `image` crate.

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

#[cfg(feature = "iterm2")]
mod iterm2;
#[cfg(feature = "kitty")]
mod kitty;
mod parser;
#[cfg(all(
    not(feature = "simple"),
    any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp")
))]
mod resize;
#[cfg(feature = "simple")]
mod simple;
#[cfg(feature = "sixel")]
mod sixel;

mod decode;
pub use decode::MAX_IMAGE_PAYLOAD;
pub(crate) use decode::{decode_image, rgb_to_rgba, scale_fit};

pub use parser::ImageParser;

pub use parser::{
    Image, ImageCtx, ImageKind, ImageParsers, ParseOutcome, ParsedImage, VirtualPlacement,
};

#[cfg(feature = "iterm2")]
pub use iterm2::{Iterm2Image, Resize, parse_iterm2, place_iterm2};
#[cfg(feature = "kitty")]
pub use kitty::{
    KittyImage, KittyMeta, KittyParser, decode_kitty_file, decode_kitty_raw, decode_kitty_rgba,
    parse_kitty_meta, place_kitty,
};
#[cfg(feature = "sixel")]
pub use sixel::{SixelImage, SixelParser, decode_sixel};

#[cfg(all(
    not(feature = "simple"),
    any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp")
))]
pub use resize::scale_down_rgba;
#[cfg(feature = "simple")]
pub use simple::scale_down_rgba;

#[cfg(all(
    not(feature = "simple"),
    not(any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp"))
))]
compile_error!(
    "jetfish_image requires the `simple` feature or a format feature (png/jpeg/gif/webp)"
);
