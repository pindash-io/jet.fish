// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph classification, fitting, and geometry.

#[cfg(feature = "std")]
pub(crate) mod fill;
#[cfg(feature = "std")]
pub(crate) mod fit;
#[cfg(feature = "std")]
pub(crate) mod geom;
pub(crate) mod kind;

#[cfg(feature = "std")]
pub use fill::{GlyphFill, Rect};
pub use kind::GlyphClass;
