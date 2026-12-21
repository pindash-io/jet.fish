// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `DECCARA` / `DECRARA` rectangle attribute ops, per `DEC STD 070`.
//!
//! [`rect_attr_mask`] normalizes the `SGR` params. [`apply_rect_flags`]
//! applies them to span flags.

use vtty::SgrFlags;

/// The four `DECCARA`/`DECRARA` attributes.
///
/// Bold, underline, blink, reverse, matching the [`SgrFlags`] bits.
const ATTR_ALL: SgrFlags =
    SgrFlags::BOLD.union(SgrFlags::UNDERLINE).union(SgrFlags::BLINK).union(SgrFlags::INVERSE);

/// Normalizes `DECCARA`/`DECRARA` `SGR` params into `(mask, value)`.
///
/// `None` for a no-op.
#[must_use]
pub const fn rect_attr_mask(attrs: &[i32], set: bool) -> Option<(SgrFlags, SgrFlags)> {
    if attrs.is_empty() {
        // `DECCARA` clears all four, and `DECRARA` is a no-op.
        return if set { Some((ATTR_ALL, SgrFlags::DEFAULT)) } else { None };
    }
    let mut mask = SgrFlags::DEFAULT;
    let mut value = SgrFlags::DEFAULT;
    let mut any = false;
    let mut i = 0;
    while i < attrs.len() {
        let a = attrs[i];
        i += 1;
        if a == 0 {
            if set {
                // `SGR 0` clears all four.
                mask = ATTR_ALL;
                value = SgrFlags::DEFAULT;
            } else {
                // `DECRARA` 0 toggles all four.
                mask = mask.union(ATTR_ALL);
            }
            any = true;
            continue;
        }
        let (flag, on) = match (set, a) {
            (_, 1) => (SgrFlags::BOLD, true),
            (_, 4) => (SgrFlags::UNDERLINE, true),
            (_, 5) => (SgrFlags::BLINK, true),
            (_, 7) => (SgrFlags::INVERSE, true),
            (true, 22) => (SgrFlags::BOLD, false),
            (true, 24) => (SgrFlags::UNDERLINE, false),
            (true, 25) => (SgrFlags::BLINK, false),
            (true, 27) => (SgrFlags::INVERSE, false),
            // `DECRARA` ignores resets. vte treats `DECRARA 3;23` as `DECRARA 3`.
            _ => continue,
        };
        mask = mask.union(flag);
        if set {
            if on {
                value = value.union(flag);
            } else {
                value = value.difference(flag);
            }
        }
        any = true;
    }
    if any {
        return Some((mask, value));
    }
    None
}

/// `DECCARA` sets the masked flags to `value`, and `DECRARA` toggles them.
#[must_use]
pub const fn apply_rect_flags(
    flags: SgrFlags,
    mask: SgrFlags,
    value: SgrFlags,
    set: bool,
) -> SgrFlags {
    if set {
        flags.difference(mask).union(value.intersection(mask))
    } else {
        flags.symmetric_difference(mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_attr_mask_normalizes_set_and_toggle() {
        // `DECCARA` 1, bold, sets mask bold and value bold.
        assert_eq!(rect_attr_mask(&[1], true), Some((SgrFlags::BOLD, SgrFlags::BOLD)));
        // `DECCARA` 22, not bold, sets mask bold and value 0.
        assert_eq!(rect_attr_mask(&[22], true), Some((SgrFlags::BOLD, SgrFlags::DEFAULT)));
        // `DECCARA` empty clears all four.
        assert_eq!(rect_attr_mask(&[], true), Some((ATTR_ALL, SgrFlags::DEFAULT)));
        // `DECCARA` 0 clears all four.
        assert_eq!(rect_attr_mask(&[0], true), Some((ATTR_ALL, SgrFlags::DEFAULT)));
        // `DECRARA` empty is a no-op.
        assert_eq!(rect_attr_mask(&[], false), None);
        // `DECRARA` 0 toggles all four.
        assert_eq!(rect_attr_mask(&[0], false), Some((ATTR_ALL, SgrFlags::DEFAULT)));
        // `DECRARA` 1 toggles bold only, resets ignored.
        assert_eq!(rect_attr_mask(&[1, 22], false), Some((SgrFlags::BOLD, SgrFlags::DEFAULT)));
    }
}
