// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph fitting and atlas keys.

pub(crate) mod fill;
pub(crate) mod fit;
pub(crate) mod geom;
pub(crate) mod kind;

pub use fill::{GlyphFill, Rect};
pub use kind::GlyphClass;
