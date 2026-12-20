// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Packed `SGR` attributes (fg | bg | flags in one u64).

use vtty::{ColorId, DEFAULT_BG_ID, DEFAULT_FG_ID, SgrFlags, UnderlineStyle};

use crate::deccara::apply_rect_flags;
use crate::style::Style;

/// The stored render-style bits.
///
/// Every [`SgrFlags`] bit except the parse-only `BLINK_RAPID` (`SGR 6`) and
/// `RESET` mark.
const STYLE_MASK: u64 =
    (SgrFlags::all().bits() & !(SgrFlags::BLINK_RAPID.bits() | SgrFlags::RESET.bits())) as u64;

const FG_SHIFT: u32 = 32;
const FG_MASK: u64 = 0xffff << FG_SHIFT;
const BG_SHIFT: u32 = 48;
const BG_MASK: u64 = 0xffff << BG_SHIFT;
const UNDERLINE_STYLE_SHIFT: u32 = 9;
const UNDERLINE_STYLE_MASK: u64 = 0b111 << UNDERLINE_STYLE_SHIFT;
const UNDERLINE_COLOR_SHIFT: u32 = 12;
/// 17 bits holding the `SGR 58` id plus one, so `0` means unset and
/// `ColorId(0)` (xterm black) round-trips.
const UNDERLINE_COLOR_MASK: u64 = 0x1_ffff << UNDERLINE_COLOR_SHIFT;

/// The compile-time guard, asserting the style bits occupy exactly the low
/// [`UNDERLINE_STYLE_SHIFT`] bits.
///
/// So [`Attrs::flags`] cannot collide with it.
const _: () = assert!(
    STYLE_MASK == (1 << UNDERLINE_STYLE_SHIFT) - 1,
    "STYLE_MASK must cover exactly the underline-style bits"
);

/// The packed `SGR` attributes.
///
/// Fg, bg, and the nine style flags in one u64.
///
/// | bits     | field                                        |
/// |----------|----------------------------------------------|
/// | `0..9`   | style flags ([`SgrFlags`], `SGR`-code order) |
/// | `9..12`  | underline style                              |
/// | `12..29` | underline color id + 1 ([`ColorId`])         |
/// | `32..48` | foreground ([`ColorId`])                     |
/// | `48..64` | background ([`ColorId`])                     |
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Attrs(u64);

impl Attrs {
    /// The default pen (a blank cell).
    ///
    /// Default fg/bg, no flags, no underline.
    pub const DEFAULT: Self =
        Self(((DEFAULT_FG_ID.0 as u64) << FG_SHIFT) | ((DEFAULT_BG_ID.0 as u64) << BG_SHIFT));

    /// Returns the style flags (the nine [`SgrFlags`] bits).
    #[must_use]
    #[inline]
    pub const fn flags(self) -> SgrFlags {
        SgrFlags::from_bits_retain((self.0 & STYLE_MASK) as u16)
    }

    /// Returns the span-level [`SgrFlags`], with `inverse` excluded.
    ///
    /// The cell screen resolves `SGR 7` at RGB level, so a span must not
    /// re-swap.
    #[must_use]
    #[inline]
    pub const fn span_flags(self) -> SgrFlags {
        self.flags().difference(SgrFlags::INVERSE)
    }

    /// Returns the foreground palette id.
    #[must_use]
    #[inline]
    pub const fn fg(self) -> ColorId {
        ColorId(((self.0 >> FG_SHIFT) & 0xffff) as u16)
    }

    /// Returns the background palette id.
    #[must_use]
    #[inline]
    pub const fn bg(self) -> ColorId {
        ColorId(((self.0 >> BG_SHIFT) & 0xffff) as u16)
    }

    /// Returns `true` if `SGR 1` bold is set.
    #[must_use]
    #[inline]
    pub const fn bold(self) -> bool {
        self.contains(SgrFlags::BOLD)
    }

    /// Returns `true` if `SGR 2` faint/dim is set.
    #[must_use]
    #[inline]
    pub const fn dim(self) -> bool {
        self.contains(SgrFlags::FAINT)
    }

    /// Returns `true` if `SGR 3` italic is set.
    #[must_use]
    #[inline]
    pub const fn italic(self) -> bool {
        self.contains(SgrFlags::ITALIC)
    }

    /// Returns `true` if underline is enabled.
    #[must_use]
    #[inline]
    pub const fn underline(self) -> bool {
        self.contains(SgrFlags::UNDERLINE)
    }

    /// Returns the underline style.
    ///
    /// 0 = off, 1..5 = single/double/curly/dotted/dashed.
    #[must_use]
    #[inline]
    pub const fn underline_style(self) -> UnderlineStyle {
        UnderlineStyle::from_stored(
            ((self.0 & UNDERLINE_STYLE_MASK) >> UNDERLINE_STYLE_SHIFT) as u8,
        )
    }

    /// Returns `true` if `SGR 5/6` blink is set.
    #[must_use]
    #[inline]
    pub const fn blink(self) -> bool {
        self.contains(SgrFlags::BLINK)
    }

    /// Returns `true` if `SGR 7` inverse video is set.
    #[must_use]
    #[inline]
    pub const fn inverse(self) -> bool {
        self.contains(SgrFlags::INVERSE)
    }

    /// Returns `true` if `SGR 8` invisible (conceal) is set.
    #[must_use]
    #[inline]
    pub const fn invisible(self) -> bool {
        self.contains(SgrFlags::INVISIBLE)
    }

    /// Returns `true` if `SGR 9` strikethrough is set.
    #[must_use]
    #[inline]
    pub const fn strikethrough(self) -> bool {
        self.contains(SgrFlags::STRIKETHROUGH)
    }

    /// Returns `true` if `SGR 53` overline is set.
    #[must_use]
    #[inline]
    pub const fn overline(self) -> bool {
        self.contains(SgrFlags::OVERLINE)
    }

    /// Returns the `SGR 58` underline color.
    ///
    /// `None` when it follows the foreground.
    #[must_use]
    #[inline]
    pub const fn underline_color(self) -> Option<ColorId> {
        match ((self.0 & UNDERLINE_COLOR_MASK) >> UNDERLINE_COLOR_SHIFT) as u32 {
            0 => None,
            c => Some(ColorId((c - 1) as u16)),
        }
    }

    /// Sets the foreground palette id.
    #[must_use]
    #[inline]
    pub const fn with_fg(self, fg: ColorId) -> Self {
        Self((self.0 & !FG_MASK) | ((fg.0 as u64) << FG_SHIFT))
    }

    /// Sets the background palette id.
    #[must_use]
    #[inline]
    pub const fn with_bg(self, bg: ColorId) -> Self {
        Self((self.0 & !BG_MASK) | ((bg.0 as u64) << BG_SHIFT))
    }

    /// Returns `true` if every style bit in `f` is set.
    #[must_use]
    #[inline]
    pub const fn contains(self, f: SgrFlags) -> bool {
        let bits = f.bits() as u64 & STYLE_MASK;
        self.0 & bits == bits
    }

    /// Returns `true` if any style bit in `f` is set.
    #[must_use]
    #[inline]
    pub const fn intersects(self, f: SgrFlags) -> bool {
        self.0 & (f.bits() as u64 & STYLE_MASK) != 0
    }

    /// Sets the style bits in `f`.
    #[must_use]
    #[inline]
    pub const fn insert(self, f: SgrFlags) -> Self {
        Self(self.0 | (f.bits() as u64 & STYLE_MASK))
    }

    /// Clears the style bits in `f`.
    #[must_use]
    #[inline]
    pub const fn remove(self, f: SgrFlags) -> Self {
        Self(self.0 & !(f.bits() as u64 & STYLE_MASK))
    }

    /// Sets or clears the style bits in `f`.
    #[must_use]
    #[inline]
    pub const fn set(self, f: SgrFlags, on: bool) -> Self {
        if on { self.insert(f) } else { self.remove(f) }
    }

    /// Toggles the style bits in `f`.
    #[must_use]
    #[inline]
    pub const fn toggle(self, f: SgrFlags) -> Self {
        Self(self.0 ^ (f.bits() as u64 & STYLE_MASK))
    }

    /// Replaces the nine style bits, keeping the underline style + fg/bg.
    const fn with_flags(self, f: SgrFlags) -> Self {
        Self((self.0 & !STYLE_MASK) | (f.bits() as u64 & STYLE_MASK))
    }

    /// Sets or clears bold.
    #[must_use]
    #[inline]
    pub const fn with_bold(self, on: bool) -> Self {
        self.set(SgrFlags::BOLD, on)
    }

    /// Sets or clears italic.
    #[must_use]
    #[inline]
    pub const fn with_italic(self, on: bool) -> Self {
        self.set(SgrFlags::ITALIC, on)
    }

    /// Sets the underline style, keeping the on/off bit in sync.
    #[must_use]
    #[inline]
    pub const fn with_underline_style(self, style: UnderlineStyle) -> Self {
        Self(
            (self.set(SgrFlags::UNDERLINE, !matches!(style, UnderlineStyle::None)).0
                & !UNDERLINE_STYLE_MASK)
                | ((style as u64) << UNDERLINE_STYLE_SHIFT),
        )
    }

    /// Sets or clears inverse video.
    #[must_use]
    #[inline]
    pub const fn with_inverse(self, on: bool) -> Self {
        self.set(SgrFlags::INVERSE, on)
    }

    /// Sets or clears the `SGR 58` underline color.
    ///
    /// `None` follows the foreground.
    #[must_use]
    #[inline]
    pub const fn with_underline_color(self, color: Option<ColorId>) -> Self {
        let c = match color {
            None => 0,
            Some(c) => c.0 as u64 + 1,
        };
        Self((self.0 & !UNDERLINE_COLOR_MASK) | (c << UNDERLINE_COLOR_SHIFT))
    }

    /// Sets or clears the style bits in `f`.
    ///
    /// Clearing `underline` also drops its style.
    #[must_use]
    #[inline]
    pub const fn apply_flags(self, f: SgrFlags, on: bool) -> Self {
        let a = self.set(f, on);
        if !on && f.contains(SgrFlags::UNDERLINE) {
            a.with_underline_style(UnderlineStyle::None)
        } else {
            a
        }
    }

    /// Applies a `DECCARA`/`DECRARA` change to the four rectangle attributes.
    ///
    /// Assigns `value` to the masked flags when `set`, and toggles them
    /// otherwise.
    #[must_use]
    pub const fn apply_rect_attr(self, mask: SgrFlags, value: SgrFlags, set: bool) -> Self {
        let f = apply_rect_flags(self.flags(), mask, value, set);
        self.with_flags(f)
    }
}

impl Attrs {
    /// Projects the packed pen to its raw [`Style`].
    #[must_use]
    #[inline]
    pub const fn to_style(self) -> Style {
        self.style_with(self.flags())
    }

    /// Projects the pen to the span [`Style`].
    ///
    /// Like [`to_style`](Self::to_style) with `inverse` excluded.
    #[must_use]
    #[inline]
    pub const fn to_span_style(self) -> Style {
        self.style_with(self.span_flags())
    }

    /// Returns the shared `fg`/`bg`/`flags`/underline projection.
    const fn style_with(self, flags: SgrFlags) -> Style {
        Style::new(self.fg(), self.bg(), flags, self.underline_style(), self.underline_color())
    }

    /// Rebuilds the pen from its raw [`Style`].
    #[must_use]
    #[inline]
    pub const fn from_style(style: Style) -> Self {
        Self::DEFAULT
            .with_fg(style.fg)
            .with_bg(style.bg)
            .with_flags(style.flags)
            .with_underline_style(style.underline_style)
            .with_underline_color(style.underline_color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_rect_attr_sets_and_toggles() {
        let mut a = Attrs::DEFAULT;
        a = a.apply_rect_attr(SgrFlags::BOLD, SgrFlags::BOLD, true);
        assert!(a.bold());
        a = a.apply_rect_attr(SgrFlags::BOLD, SgrFlags::BOLD, false); // toggle off
        assert!(!a.bold());
        let all = SgrFlags::BOLD | SgrFlags::UNDERLINE | SgrFlags::BLINK | SgrFlags::INVERSE;
        a = a.apply_rect_attr(all, SgrFlags::DEFAULT, true); // clear all
        assert!(!a.underline() && !a.blink() && !a.inverse());
    }

    /// `SGR 6` (`BLINK_RAPID`) is parse-only.
    ///
    /// Must not leak into the packed underline-style bits (9..11).
    #[test]
    fn apply_flags_masks_parse_only_bits() {
        let a = Attrs::DEFAULT.apply_flags(SgrFlags::BLINK_RAPID, true);
        assert_eq!(a.underline_style(), UnderlineStyle::None);
        assert_eq!(a.flags(), SgrFlags::DEFAULT);
    }

    #[test]
    fn span_flags_excludes_inverse() {
        let mut a = Attrs::DEFAULT;
        a = a.with_bold(true).with_italic(true).with_inverse(true);
        let flags = a.span_flags();
        assert!(flags.contains(SgrFlags::BOLD));
        assert!(flags.contains(SgrFlags::ITALIC));
        // inverse is excluded: the cell screen resolves it at RGB level.
        assert!(!flags.contains(SgrFlags::INVERSE));
    }

    #[test]
    fn to_span_style_excludes_inverse_but_keeps_bold() {
        let a = Attrs::DEFAULT.with_bold(true).with_inverse(true);
        let style = a.to_span_style();
        assert!(style.flags.contains(SgrFlags::BOLD));
        assert!(!style.flags.contains(SgrFlags::INVERSE));
        // `to_style` keeps the full flags (inverse included).
        assert!(a.to_style().flags.contains(SgrFlags::INVERSE));
    }

    #[test]
    fn clearing_underline_drops_its_style_but_keeps_its_color() {
        let a = Attrs::DEFAULT
            .with_underline_style(UnderlineStyle::Curly)
            .with_underline_color(Some(ColorId(3)));
        assert!(a.underline());
        let off = a.apply_flags(SgrFlags::UNDERLINE, false);
        assert!(!off.underline());
        // `SGR 24` drops the style, so a later `SGR 4` does not resume curly.
        assert_eq!(off.underline_style(), UnderlineStyle::None);
        // `SGR 24` leaves `SGR 58` alone: they are separate attributes, and the
        // colour is simply unused until underline returns.
        assert_eq!(off.underline_color(), Some(ColorId(3)));
        assert_eq!(
            off.with_underline_color(None).underline_color(),
            None,
            "only SGR 59 clears the colour"
        );
    }

    #[test]
    fn the_underline_style_carries_the_flag_both_ways() {
        let a = Attrs::DEFAULT.with_underline_style(UnderlineStyle::Double);
        assert!(a.underline(), "a style other than None enables the flag");
        let b = a.with_underline_style(UnderlineStyle::None);
        assert!(!b.underline(), "None clears the flag");
    }

    /// `ColorId(0)` (xterm black) is a valid `SGR 58` color, not `None`.
    #[test]
    fn underline_color_zero_is_not_none() {
        let a = Attrs::DEFAULT.with_underline_color(Some(ColorId(0)));
        assert_eq!(a.underline_color(), Some(ColorId(0)));
        // The default cell still has no underline color.
        assert_eq!(Attrs::DEFAULT.underline_color(), None);
        // `SGR 59` clears it back to `None`.
        assert_eq!(a.with_underline_color(None).underline_color(), None);
    }
}
