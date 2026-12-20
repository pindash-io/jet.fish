// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Sixel, kitty graphics, and iTerm2 inline image decoders.
//!
//! Decoding only: the parsers turn terminal image payloads into RGBA pixel
//! buffers, and the host owns rasterization.
//!
//! # Features
//!
//! - `kitty` (default): the kitty graphics protocol (`DCS q` / `APC _G`).
//! - `iterm2` (default): iTerm2 inline images (`OSC 1337;File=...`).
//! - `sixel` (default): DEC sixel graphics (`DCS q`).
//! - `simple` (default): a lightweight PNG decoder plus a SIMD box resize
//!   (implies `std`).
//! - `png`/`jpeg`/`gif`/`webp`: format decoders through the `image` crate
//!   (each implies `std`).
//! - `std` (default): the standard library, required by `simple`, the format
//!   features, and `decode_kitty_file`.
//!
//! A decode backend is required (`simple` or one of the
//! `png`/`jpeg`/`gif`/`webp` features) since the kitty and iTerm2 parsers
//! decode PNG payloads through it.
//!
//! # Examples
//!
//! Parse an iTerm2 inline image:
//!
//! ```
//! use jetfish_image::parse_iterm2;
//!
//! let params: [&[u8]; 2] = [b"1337", b"File=inline=1:AAAA"];
//! let img = parse_iterm2(&params).unwrap();
//! assert_eq!(img.bytes, vec![0, 0, 0]);
//! ```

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
#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;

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
#[cfg(any(feature = "kitty", feature = "iterm2"))]
pub(crate) use decode::decode_image;
#[cfg(feature = "kitty")]
pub(crate) use decode::rgb_to_rgba;
#[cfg(feature = "iterm2")]
#[cfg_attr(docsrs, doc(cfg(feature = "iterm2")))]
pub use iterm2::{Iterm2Image, Resize, parse_iterm2, place_iterm2};
#[cfg(all(feature = "std", feature = "kitty"))]
#[cfg_attr(docsrs, doc(cfg(all(feature = "std", feature = "kitty"))))]
pub use kitty::decode_kitty_file;
#[cfg(feature = "kitty")]
#[cfg_attr(docsrs, doc(cfg(feature = "kitty")))]
pub use kitty::{
    KittyImage, KittyMeta, KittyParser, decode_kitty_raw, decode_kitty_rgba, place_kitty,
};
pub use parser::{
    Image, ImageCtx, ImageKind, ImageParser, ImageParsers, ParseOutcome, ParsedImage,
    VirtualPlacement,
};
#[cfg(all(
    not(feature = "simple"),
    any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp")
))]
#[cfg_attr(
    docsrs,
    doc(cfg(all(
        not(feature = "simple"),
        any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp")
    )))
)]
pub use resize::scale_down_rgba;
#[cfg(feature = "simple")]
#[cfg_attr(docsrs, doc(cfg(feature = "simple")))]
pub use simple::scale_down_rgba;
#[cfg(feature = "sixel")]
#[cfg_attr(docsrs, doc(cfg(feature = "sixel")))]
pub use sixel::{SixelImage, SixelParser, decode_sixel};

#[cfg(not(any(
    feature = "simple",
    feature = "png",
    feature = "jpeg",
    feature = "gif",
    feature = "webp"
)))]
compile_error!(
    "jetfish_image requires the `simple` feature or a format feature (png/jpeg/gif/webp)"
);
