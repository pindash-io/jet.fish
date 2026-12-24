// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph classification.

/// The glyph's rendering kind: the input to `GlyphMode::new`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlyphClass {
    /// Color/bitmap emoji, contain + centered.
    Emoji,
    /// Block-element / shade-dot fill glyph, pinned to the cell.
    Fill,
    /// Nerd Font PUA icon, scaled down to the cell.
    Icon,
    /// Powerline separator, uniformly scaled to the cell height.
    Powerline,
    /// Box-drawing border, natural bearing, pinned to the cell grid so table
    /// columns rejoin even after a packed fallback run.
    BoxDrawing,
    /// 0-cell combining mark: centered over its base.
    Mark,
    /// 0-cell combining mark the shaper positioned vertically, Tibetan
    /// vowels and subjoined consonants: centered, no manual lift.
    ShapedMark,
    /// 0-cell mark inside a multi-char cluster whose position is baked
    /// into the glyph, Khmer subscripts and vowel signs: natural bearing,
    /// baseline.
    ClusterMark,
    /// 2+ cell glyph: natural bearing, baseline.
    Wide,
    /// Regular 1-cell glyph, natural bearing, baseline.
    Text,
}

impl GlyphClass {
    /// Classifies a mask glyph's kind from its cell count,
    /// fill codepoint, and char.
    #[must_use]
    pub const fn new(cells: u8, block_char: u32, c: Option<char>) -> Self {
        match cells {
            0 => Self::Mark,
            2.. => Self::Wide,
            _ if block_char != 0 => Self::Fill,
            _ => match c {
                Some(c) if is_nerd_icon(c) || is_enclosed_alphanumeric(c) => Self::Icon,
                Some(c) if is_powerline(c) => Self::Powerline,
                Some(c) if is_box_drawing(c) => Self::BoxDrawing,
                _ => Self::Text,
            },
        }
    }
}

/// The private-use Nerd Font icon.
pub(crate) const fn is_nerd_icon(c: char) -> bool {
    let pua = matches!(
        c,
        '\u{E000}'..='\u{F8FF}'
            | '\u{F0000}'..='\u{FFFFD}'
            | '\u{100000}'..='\u{10FFFD}'
    );
    pua && !matches!(c, '\u{E0B0}'..='\u{E0D7}')
}

/// The box-drawing range `U+2500..=U+257F` plus the DEC scan lines
/// `U+23BA..=U+23BD`, pinned so table columns rejoin.
pub(crate) const fn is_box_drawing(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{257F}' | '\u{23BA}'..='\u{23BD}')
}

/// The powerline separator range, `U+E0B0..=U+E0D7`.
pub(crate) const fn is_powerline(c: char) -> bool {
    matches!(c, '\u{E0B0}'..='\u{E0D7}')
}

/// The Enclosed Alphanumerics block, `U+2460..U+24FF`.
///
/// Font draws them ~2 cells wide while the grid is 1, so
/// they scale down to fit.
pub(crate) const fn is_enclosed_alphanumeric(c: char) -> bool {
    matches!(c, '\u{2460}'..='\u{24FF}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glyph::fill::GlyphFill;

    /// The full char → class path: width, then block char, then
    /// [`GlyphClass::new`]. The emoji/mark refinements live in
    /// `collect/positioned.rs`.
    fn classify(c: char) -> GlyphClass {
        let cells = vtty_width::cell_width(c).unwrap_or(0) as u8;
        let block_char = if cells == 1 && GlyphFill::new(c).is_some() { c as u32 } else { 0 };
        GlyphClass::new(cells, block_char, Some(c))
    }

    #[test]
    fn checklist_text() {
        for c in ['a', 'A', '0', ' ', 'é', 'α', '∑'] {
            assert_eq!(classify(c), GlyphClass::Text, "{c:?}");
        }
    }

    #[test]
    fn checklist_wide() {
        for c in ['中', '한', 'あ', 'Ａ', '。'] {
            assert_eq!(classify(c), GlyphClass::Wide, "{c:?}");
        }
    }

    #[test]
    fn checklist_fill() {
        for c in ['█', '▌', '▀', '▄', '░', '▓'] {
            assert_eq!(classify(c), GlyphClass::Fill, "{c:?}");
        }
    }

    #[test]
    fn checklist_icon_nerd_and_enclosed() {
        // Nerd Font PUA icons.
        for c in ['\u{F418}', '\u{E718}', '\u{F1E17}'] {
            assert_eq!(classify(c), GlyphClass::Icon, "{c:?}");
        }
        // Enclosed alphanumerics.
        for c in ['\u{2460}', '\u{2461}', '\u{2469}', '\u{24FF}'] {
            assert_eq!(classify(c), GlyphClass::Icon, "{c:?}");
        }
    }

    #[test]
    fn checklist_powerline() {
        for c in ['\u{E0B0}', '\u{E0B1}', '\u{E0B2}'] {
            assert_eq!(classify(c), GlyphClass::Powerline, "{c:?}");
        }
    }

    #[test]
    fn checklist_box_drawing() {
        for c in ['─', '│', '┌', '╔', '⎺'] {
            assert_eq!(classify(c), GlyphClass::BoxDrawing, "{c:?}");
        }
    }

    #[test]
    fn checklist_mark() {
        for c in ['\u{0301}', '\u{20DD}'] {
            assert_eq!(classify(c), GlyphClass::Mark, "{c:?}");
        }
    }
}
