// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! SGR color resolution: a [`Style`] plus a palette resolve to the packed fg/bg.

use jetfish_color::{ColorPair, Palette};
use vtty::{ColorId, DEFAULT_BG_ID, DEFAULT_FG_ID, SgrFlags, blend_faint};

use crate::style::Style;

/// Resolves the effective fg/bg after faint/invisible/inverse.
///
/// `DECSCNM` is applied separately via [`reverse_colors`].
#[must_use]
#[inline]
pub const fn apply_sgr_effects(
    fg: u32,
    bg: u32,
    dim: bool,
    invisible: bool,
    inverse: bool,
) -> ColorPair {
    let fg = match (invisible, dim) {
        (true, _) => bg,
        (false, true) => blend_faint(fg, bg),
        (false, false) => fg,
    };
    if inverse { ColorPair::new(bg, fg) } else { ColorPair::new(fg, bg) }
}

/// `DECSCNM` reverse video.
///
/// Swaps only the reserved default ids, leaving indexed and RGB colors
/// untouched.
#[must_use]
#[inline]
pub const fn reverse_colors(fg: ColorId, bg: ColorId, reverse: bool) -> (ColorId, ColorId) {
    if !reverse {
        return (fg, bg);
    }
    let fg = if fg.0 == DEFAULT_FG_ID.0 { DEFAULT_BG_ID } else { fg };
    let bg = if bg.0 == DEFAULT_BG_ID.0 { DEFAULT_FG_ID } else { bg };
    (fg, bg)
}

/// `SGR 1` (bold) maps the 8 normal ANSI fg colors to their bright half.
///
/// Adds 8 to the id when `bright` is set.
#[must_use]
#[inline]
pub const fn bold_to_bright(fg: ColorId, bold: bool, bright: bool) -> ColorId {
    if bold && bright && fg.0 < 8 { ColorId(fg.0 + 8) } else { fg }
}

/// Resolves a cell or span's fg/bg RGB in canonical order.
///
/// Reverse, bold, bright, resolve, then faint/invisible/inverse.
#[must_use]
#[inline]
pub fn resolve_colors(
    palette: &Palette,
    style: Style,
    reverse: bool,
    engine_fg: u32,
    engine_bg: u32,
    bold_is_bright: bool,
) -> ColorPair {
    let (fg, bg) = reverse_colors(style.fg, style.bg, reverse);
    let fg = bold_to_bright(fg, style.flags.contains(SgrFlags::BOLD), bold_is_bright);
    let fg = palette.resolve(fg, engine_fg, engine_bg);
    let bg = palette.resolve(bg, engine_fg, engine_bg);
    apply_sgr_effects(
        fg,
        bg,
        style.flags.contains(SgrFlags::FAINT),
        style.flags.contains(SgrFlags::INVISIBLE),
        style.flags.contains(SgrFlags::INVERSE),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_sgr_effects_conceals_faints_and_inverts() {
        let fg = 0xff0000ff;
        let bg = 0x000000ff;
        // No effects: unchanged.
        assert_eq!(apply_sgr_effects(fg, bg, false, false, false), ColorPair::new(fg, bg));
        // Invisible paints the fg with the bg.
        assert_eq!(apply_sgr_effects(fg, bg, false, true, false), ColorPair::new(bg, bg));
        // Faint blends the fg toward the bg.
        let ColorPair { fg: dimmed, bg: kept } = apply_sgr_effects(fg, bg, true, false, false);
        assert_ne!(dimmed, fg);
        assert_eq!(kept, bg);
        // Inverse swaps.
        assert_eq!(apply_sgr_effects(fg, bg, false, false, true), ColorPair::new(bg, fg));
    }

    #[test]
    fn reverse_colors_swaps_only_the_reserved_defaults() {
        // The pair the caller passed is returned unchanged when `DECSCNM` is off.
        assert_eq!(
            reverse_colors(DEFAULT_FG_ID, DEFAULT_BG_ID, false),
            (DEFAULT_FG_ID, DEFAULT_BG_ID)
        );
        // On: a default id crosses to the other default ...
        assert_eq!(
            reverse_colors(DEFAULT_FG_ID, DEFAULT_BG_ID, true),
            (DEFAULT_BG_ID, DEFAULT_FG_ID)
        );
        // ... while an indexed or RGB color is left as it is, so reverse video
        // does not recolour a palette the theme chose deliberately.
        let red = ColorId(1);
        let blue = ColorId(4);
        assert_eq!(reverse_colors(red, blue, true), (red, blue));
        assert_eq!(reverse_colors(red, DEFAULT_BG_ID, true), (red, DEFAULT_FG_ID));
    }

    #[test]
    fn bold_to_bright_only_lifts_the_normal_half() {
        let normal = ColorId(1);
        let already_bright = ColorId(9);
        // Both switches must be on.
        assert_eq!(bold_to_bright(normal, true, true), ColorId(9));
        assert_eq!(bold_to_bright(normal, true, false), normal);
        assert_eq!(bold_to_bright(normal, false, true), normal);
        // An index already in the bright half is not lifted again.
        assert_eq!(bold_to_bright(already_bright, true, true), already_bright);
        // The default fg (an id above the 16 ANSI colors) is untouched.
        assert_eq!(bold_to_bright(DEFAULT_FG_ID, true, true), DEFAULT_FG_ID);
    }

    #[test]
    fn resolve_colors_lifts_bold_to_bright() {
        let palette = Palette::new();
        let style = Style::colors(ColorId(1), DEFAULT_BG_ID, SgrFlags::BOLD);
        let ColorPair { fg, .. } = resolve_colors(&palette, style, false, 0, 0, true);
        assert_eq!(fg, palette.resolve(ColorId(9), 0, 0), "bold fg 1 resolves to bright 9");
    }
}
