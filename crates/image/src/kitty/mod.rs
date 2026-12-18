// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Kitty graphics protocol (`DCS q` / `APC _G`).

mod decode;
mod meta;
mod parser;

#[cfg(feature = "std")]
pub use decode::decode_kitty_file;
pub use decode::{decode_kitty_raw, decode_kitty_rgba};
pub use meta::{KittyImage, KittyMeta};
pub use parser::{KittyParser, place_kitty};

#[cfg(test)]
mod tests;
