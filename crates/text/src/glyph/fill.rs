// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Fill shapes.

use glam::Vec2;
use vello_cpu::peniko::FontData;

use crate::font::FontManager;

/// A fill glyph's cell-fraction rectangle `(x, y, w, h)`, each 0..1.
pub type Rect = (f32, f32, f32, f32);

/// A glyph's fill shape.
///
/// Solid rects, a shade dot pattern, or none.
#[derive(Clone, Copy, Debug)]
pub enum GlyphFill {
    /// Solid rectangles drawn as whole-pixel fills.
    Rects(&'static [Rect]),
    /// Shade dots (`░▒▓`).
    ///
    /// Keep the font glyph, scaled non-uniformly.
    Shade,
    /// Not a fill glyph.
    None,
}

impl GlyphFill {
    /// The fill shape for a char.
    ///
    /// Solid rects, a shade dot pattern, or none (incl. the Geometric Shapes,
    /// which keep their own margins).
    #[must_use]
    pub const fn new(c: char) -> Self {
        const E: f32 = 0.125;
        const H: f32 = 0.5;
        // Contiguous block elements U+2580..U+259F, indexed by codepoint.
        // The shades (U+2591..U+2593) keep the font glyph: their slots are
        // empty and filtered out below.
        const RECTS: [&[Rect]; 32] = [
            // U+2580 ▀ upper half
            &[(0.0, 0.0, 1.0, H)],
            // U+2581 ▁ lower 1/8
            &[(0.0, 1.0 - E, 1.0, E)],
            // U+2582 ▂ lower 2/8
            &[(0.0, 1.0 - 2.0 * E, 1.0, 2.0 * E)],
            // U+2583 ▃ lower 3/8
            &[(0.0, 1.0 - 3.0 * E, 1.0, 3.0 * E)],
            // U+2584 ▄ lower half
            &[(0.0, H, 1.0, H)],
            // U+2585 ▅ lower 5/8
            &[(0.0, 1.0 - 5.0 * E, 1.0, 5.0 * E)],
            // U+2586 ▆ lower 6/8
            &[(0.0, 1.0 - 6.0 * E, 1.0, 6.0 * E)],
            // U+2587 ▇ lower 7/8
            &[(0.0, 1.0 - 7.0 * E, 1.0, 7.0 * E)],
            // U+2588 █ full block
            &[(0.0, 0.0, 1.0, 1.0)],
            // U+2589 ▉ left 7/8
            &[(0.0, 0.0, 1.0 - E, 1.0)],
            // U+258A ▊ left 6/8
            &[(0.0, 0.0, 1.0 - 2.0 * E, 1.0)],
            // U+258B ▋ left 5/8
            &[(0.0, 0.0, 1.0 - 3.0 * E, 1.0)],
            // U+258C ▌ left half
            &[(0.0, 0.0, H, 1.0)],
            // U+258D ▍ left 3/8
            &[(0.0, 0.0, 3.0 * E, 1.0)],
            // U+258E ▎ left 2/8
            &[(0.0, 0.0, 2.0 * E, 1.0)],
            // U+258F ▏ left 1/8
            &[(0.0, 0.0, E, 1.0)],
            // U+2590 ▐ right half
            &[(H, 0.0, H, 1.0)],
            // U+2591 ░ light shade: font glyph, not rects.
            &[],
            // U+2592 ▒ medium shade: font glyph, not rects.
            &[],
            // U+2593 ▓ dark shade: font glyph, not rects.
            &[],
            // U+2594 ▔ upper 1/8
            &[(0.0, 0.0, 1.0, E)],
            // U+2595 ▕ right 1/8
            &[(1.0 - E, 0.0, E, 1.0)],
            // U+2596 ▖ lower-left quadrant
            &[(0.0, H, H, H)],
            // U+2597 ▗ lower-right quadrant
            &[(H, H, H, H)],
            // U+2598 ▘ upper-left quadrant
            &[(0.0, 0.0, H, H)],
            // U+2599 ▙ upper-left + lower-left + lower-right
            &[(0.0, 0.0, H, 1.0), (H, H, H, H)],
            // U+259A ▚ upper-left + lower-right
            &[(0.0, 0.0, H, H), (H, H, H, H)],
            // U+259B ▛ upper-left + upper-right + lower-left
            &[(0.0, 0.0, 1.0, H), (0.0, H, H, H)],
            // U+259C ▜ upper-left + upper-right + lower-right
            &[(0.0, 0.0, 1.0, H), (H, H, H, H)],
            // U+259D ▝ upper-right quadrant
            &[(H, 0.0, H, H)],
            // U+259E ▞ upper-right + lower-left
            &[(H, 0.0, H, H), (0.0, H, H, H)],
            // U+259F ▟ upper-right + lower-left + lower-right
            &[(H, 0.0, H, 1.0), (0.0, H, H, H)],
        ];

        // Shades keep the font glyph; the Geometric Shapes (`■▬▮`
        // U+25A0..U+25AE) are standalone shapes with their own margins and
        // aspect, not cell-tiling blocks: they stay rasterized.
        if matches!(c, '\u{2591}' | '\u{2592}' | '\u{2593}') {
            return Self::Shade;
        }
        let idx = (c as u32).wrapping_sub(0x2580) as usize;
        if idx >= RECTS.len() {
            return Self::None;
        }
        Self::Rects(RECTS[idx])
    }

    /// Whether this is a fill glyph (rects or shade), not `None`.
    pub const fn is_some(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// A shade block's sub-pixel placement.
///
/// The ink's fractional x/y offset and its top offset from the cell top.
#[derive(Clone, Copy)]
pub(crate) struct FillScale {
    pub offset: Vec2,
    pub top: f32,
}

/// Resolves the fill's scale for a shade block.
///
/// `None` when the glyph has no outline (a color/bitmap glyph).
#[must_use]
pub(crate) fn fill_scale(
    font_data: &FontData,
    font_size: f32,
    glyph_id: u32,
    block_ascent: f32,
) -> Option<FillScale> {
    FontManager::glyph_ink_bounds(font_data, font_size, glyph_id).map(|(x0, _, _, y1)| {
        let offset = Vec2::new(x0 - x0.floor(), -y1 - (-y1).floor());
        // The ink's top offset from the cell top: a bottom quadrant's
        // `y_max` is below the ascent, so its ink sits in the bottom half.
        let top = block_ascent - y1;
        FillScale { offset, top }
    })
}
