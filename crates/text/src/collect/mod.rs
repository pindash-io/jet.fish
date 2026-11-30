// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Parley layout to positioned glyph runs.

mod brush;
mod builder;
mod positioned;
mod runs;

pub use brush::ColorBrush;
pub use builder::collect_glyph_runs;
pub use positioned::PositionedGlyph;
pub use runs::GlyphRunInfo;

#[cfg(test)]
#[path = "../../tests/collect/mod.rs"]
mod tests;
