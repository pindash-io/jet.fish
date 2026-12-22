// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Dependency-light `PNG` decode and `RGBA` resize, the `simple` feature.
//!
//! A hand-rolled `png` decoder with simd color expansion and a premultiplied
//! box downscale.

#[cfg(not(any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp")))]
mod resize;

#[cfg(not(any(feature = "png", feature = "jpeg", feature = "gif", feature = "webp")))]
pub use resize::scale_down_rgba;

/// `PNG` decode + color expansion, used by the kitty/iTerm2 parsers.
#[cfg(any(feature = "kitty", feature = "iterm2"))]
pub(crate) mod decode;

#[cfg(test)]
mod tests;
