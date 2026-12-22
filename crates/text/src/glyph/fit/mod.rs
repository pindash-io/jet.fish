// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Fit and placement.

use glam::{U16Vec2, Vec2};

use super::fill::FillScale;
use super::kind::GlyphClass;

/// The way a glyph's ink fits its cell box: the CSS `object-fit` analogue.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum GlyphFit {
    /// `contain` with a per-side inset, color/bitmap emoji.
    Contain { inset: f32 },
    /// `scale-down`: contain, never upscale, nerd icons, enclosed `⑩`.
    ScaleDown,
    /// `fill`: natural size plus a sub-pixel offset, the shade blocks.
    Fill,
    /// Uniform scale to the cell height, powerline separators.
    UniformHeight,
    /// Natural ink, outline text, powerline, box-drawing, marks.
    None,
}

impl GlyphFit {
    /// `contain` with a per-side inset, the emoji pad.
    const fn contain(inset: f32) -> Self {
        Self::Contain { inset }
    }

    /// Returns the aspect-preserving scale factor; `Contain` and `ScaleDown`
    /// fit, the rest are 1.0.
    #[must_use]
    #[inline]
    pub(crate) const fn scale(self, cells: u8, cell: Vec2, slot: U16Vec2) -> f32 {
        let w = (cells as f32).max(1.0) * cell.x / (slot.x as f32).max(1.0);
        let h = cell.y / (slot.y as f32).max(1.0);
        match self {
            // The per-side inset keeps emoji from touching its neighbours.
            Self::Contain { inset } => (w * inset).min(h),
            Self::ScaleDown => w.min(h).min(1.0),
            Self::Fill | Self::UniformHeight | Self::None => 1.0,
        }
    }
}

/// The horizontal ink placement within the cell box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HAlign {
    /// Center in an `cells`-cell span; `snap` rounds to the grid.
    Center { cells: u8, snap: bool },
    /// Natural left bearing, outline text, powerline, box-drawing.
    Bearing,
    /// Pin to the cell origin, the shade blocks' negative bearing.
    Block,
}

impl HAlign {
    /// Returns the span cells, 0 for non-centered modes.
    pub(crate) const fn span(self) -> u8 {
        match self {
            Self::Center { cells, .. } => cells,
            Self::Bearing | Self::Block => 0,
        }
    }
}

/// The vertical ink placement within the cell box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum VAlign {
    /// Center in the cell, snapped to the whole-pixel grid.
    Center,
    /// Natural baseline, outline text, powerline, box-drawing.
    Baseline,
    /// Pin to the cell top, the shade blocks.
    Block,
    /// Combining mark, anchored at its natural position, with above-marks
    /// lifted to the base's top.
    Mark,
}

/// The rendering mode: the fit and alignment.
#[derive(Clone, Copy)]
pub(crate) struct GlyphMode {
    pub(crate) fit: GlyphFit,
    pub(crate) h: HAlign,
    pub(crate) v: VAlign,
}

impl GlyphMode {
    /// Returns the mode for a glyph kind.
    #[must_use]
    pub(crate) const fn new(kind: GlyphClass, cells: u8) -> Self {
        match kind {
            GlyphClass::Emoji => Self {
                fit: GlyphFit::contain(crate::config::EMOJI_CELL_INSET),
                h: HAlign::Center { cells: if cells == 0 { 1 } else { cells }, snap: false },
                v: VAlign::Center,
            },
            GlyphClass::Fill => Self { fit: GlyphFit::Fill, h: HAlign::Block, v: VAlign::Block },
            GlyphClass::Icon => Self {
                fit: GlyphFit::ScaleDown,
                h: HAlign::Center { cells: 1, snap: false },
                v: VAlign::Center,
            },
            GlyphClass::Powerline => {
                Self { fit: GlyphFit::UniformHeight, h: HAlign::Bearing, v: VAlign::Center }
            }
            GlyphClass::BoxDrawing => {
                Self { fit: GlyphFit::None, h: HAlign::Bearing, v: VAlign::Baseline }
            }
            GlyphClass::Mark => Self {
                fit: GlyphFit::None,
                h: HAlign::Center { cells: 1, snap: true },
                v: VAlign::Mark,
            },
            GlyphClass::ShapedMark => Self {
                fit: GlyphFit::None,
                h: HAlign::Center { cells: 1, snap: true },
                v: VAlign::Baseline,
            },
            GlyphClass::ClusterMark => {
                Self { fit: GlyphFit::None, h: HAlign::Bearing, v: VAlign::Baseline }
            }
            GlyphClass::Wide => {
                Self { fit: GlyphFit::None, h: HAlign::Bearing, v: VAlign::Baseline }
            }
            GlyphClass::Text => {
                Self { fit: GlyphFit::None, h: HAlign::Bearing, v: VAlign::Baseline }
            }
        }
    }
}

impl GlyphMode {
    /// Returns the fill's scale for the rect-drawn kinds.
    pub(crate) fn fill(self, query: impl FnOnce() -> Option<FillScale>) -> Option<FillScale> {
        match self.fit {
            GlyphFit::Fill => query(),
            _ => None,
        }
    }

    /// Returns the ink scale, with the powerline fit's ink height from the
    /// callback.
    pub(crate) fn scale(self, cell: Vec2, slot: U16Vec2, ink_height: impl FnOnce() -> f32) -> f32 {
        match self.fit {
            GlyphFit::UniformHeight => cell.y / ink_height().max(1.0),
            fit => fit.scale(self.h.span(), cell, slot),
        }
    }
}

#[cfg(test)]
mod tests;
