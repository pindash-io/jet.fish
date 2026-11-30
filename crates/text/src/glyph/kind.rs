// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph classification.

/// A glyph's rendering kind: the input to `GlyphMode::new`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum GlyphKind {
    /// Color/bitmap emoji: contain + centered.
    Emoji,
    /// Block-element / shade-dot fill glyph: pinned to the cell.
    Fill,
    /// Nerd Font pua icon: scaled down to the cell.
    Icon,
    /// Powerline separator: uniformly scaled to the cell height.
    Powerline,
    /// 0-cell combining mark: centered over its base.
    Mark,
    /// 2+ cell glyph: centered horizontally, baseline.
    Wide,
    /// Regular 1-cell glyph: natural bearing, baseline.
    Text,
}

impl GlyphKind {
    /// Classify a mask glyph's kind from its cell count, fill codepoint, and
    /// char.
    pub(crate) const fn new(
        cells: u8,
        block_char: u32,
        c: Option<char>,
    ) -> Self {
        if cells == 0 {
            Self::Mark
        } else if cells >= 2 {
            Self::Wide
        } else if block_char != 0 {
            Self::Fill
        } else {
            match c {
                Some(c) if is_nerd_icon(c) || is_enclosed_alphanumeric(c) => {
                    Self::Icon
                }
                Some(c) if is_powerline(c) => Self::Powerline,
                _ => Self::Text,
            }
        }
    }
}

/// A private-use Nerd Font icon: its ink is wider than the cell, so a
/// 1-cell icon scales down. Powerline and box-drawing glyphs stay natural.
pub(crate) const fn is_nerd_icon(c: char) -> bool {
    let pua = matches!(
        c,
        '\u{E000}'..='\u{F8FF}'
            | '\u{F0000}'..='\u{FFFFD}'
            | '\u{100000}'..='\u{10FFFD}'
    );
    pua && !matches!(c, '\u{E0B0}'..='\u{E0D7}')
}

/// A powerline separator (U+E0B0..=U+E0D7): drawn for the un-rounded line
/// height, so its ink is taller than the cell and is scaled to fit.
pub(crate) const fn is_powerline(c: char) -> bool {
    matches!(c, '\u{E0B0}'..='\u{E0D7}')
}

/// The Enclosed Alphanumerics block (`U+2460..U+24FF`): the font draws them
/// ~2 cells wide while the grid is 1, so they scale down to fit.
pub(crate) const fn is_enclosed_alphanumeric(c: char) -> bool {
    matches!(c, '\u{2460}'..='\u{24FF}')
}
