// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! DEC sixel decoder, `DCS q <sixel> st` to an `RGB` pixel buffer, per
//! [`DEC STD 070`].
//!
//! [`DEC STD 070`]: <https://vt100.net/docs/vt3xx-gp/chapter14.html>

mod decode;
mod image;
mod parser;

pub use decode::decode_sixel;
pub use image::SixelImage;
pub use parser::SixelParser;

#[cfg(test)]
mod tests;
