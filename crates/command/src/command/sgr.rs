// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `SGR` (`CSI ... m`) apply driver and palette resolution.
//!
//! The raw [`Sgr`] type and its parsers live in `vtty`; this keeps the
//! screen-specific apply driver.

use jetfish_color::Palette;
use vtty::{ColorId, ColorSpec, Effects, single_effect, two_simple_effects};

use crate::commands::Apply;

/// Applies every effect of an `SGR` sequence to `s`.
///
/// In sequence order. The single-effect shape takes `single_effect`;
/// everything else decodes and applies one effect at a time, so no effect
/// list is ever built.
#[inline]
pub fn for_each_effect<S: Apply + ?Sized>(s: &mut S, params: &[i32], sep: u16) {
    if let Some(e) = single_effect(params, sep) {
        s.apply_effect(e);
        return;
    }
    if let Some((a, b)) = two_simple_effects(params, sep) {
        s.apply_effect(a);
        s.apply_effect(b);
        return;
    }
    for e in Effects::new(params, sep) {
        s.apply_effect(e);
    }
}

/// Returns [`resolve_color`] for the ANSI/256-color arms.
///
/// `Rgb` is inserted into the palette.
#[must_use]
#[inline]
pub fn resolve_spec(palette: &mut Palette, spec: ColorSpec, default: ColorId) -> ColorId {
    match spec {
        ColorSpec::Rgb(rgb) => palette.insert_rgb(rgb),
        other => resolve_color(other, default),
    }
}

/// Resolves the ANSI/256-color arms without touching the palette.
///
/// So the hot color-`SGR` path skips the `palette_mut()` materialize + `Arc`
/// clone. Callers route `ColorSpec::Rgb` to the palette themselves
/// ([`resolve_spec`]).
#[must_use]
#[inline]
pub fn resolve_color(spec: ColorSpec, default: ColorId) -> ColorId {
    match spec {
        ColorSpec::Default => default,
        ColorSpec::Ansi(i) | ColorSpec::Indexed(i) => ColorId(i),
        ColorSpec::Rgb(_) => unreachable!("Rgb resolves via the palette"),
    }
}
