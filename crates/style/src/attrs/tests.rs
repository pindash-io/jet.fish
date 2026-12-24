// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Style attrs tests.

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

/// `SGR 6`, `BLINK_RAPID`, is parse-only.
///
/// Must not leak into the packed underline-style bits at `9..11`.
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
    // inverse is excluded, the cell screen resolves it at RGB level.
    assert!(!flags.contains(SgrFlags::INVERSE));
}

#[test]
fn to_span_style_excludes_inverse_but_keeps_bold() {
    let a = Attrs::DEFAULT.with_bold(true).with_inverse(true);
    let style = a.to_span_style();
    assert!(style.flags.contains(SgrFlags::BOLD));
    assert!(!style.flags.contains(SgrFlags::INVERSE));
    // `to_style` keeps the full flags, inverse included.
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
    // `SGR 24` leaves `SGR 58` alone. They are separate attributes, and the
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

/// `ColorId(0)`, xterm black, is a valid `SGR 58` color, not `None`.
#[test]
fn underline_color_zero_is_not_none() {
    let a = Attrs::DEFAULT.with_underline_color(Some(ColorId(0)));
    assert_eq!(a.underline_color(), Some(ColorId(0)));
    // The default cell still has no underline color.
    assert_eq!(Attrs::DEFAULT.underline_color(), None);
    // `SGR 59` clears it back to `None`.
    assert_eq!(a.with_underline_color(None).underline_color(), None);
}
