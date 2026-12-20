// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The Indic syllable-join model.
//!
//! Folded [`Insc`] (baked in `vtty_width`) plus the script-specific pieces the
//! Unicode `InSC` property cannot express.

pub use vtty_width::Insc;

/// Returns the folded [`Insc`] (the Indic syllable class) of `c`.
#[inline]
#[must_use]
pub fn insc(c: char) -> Insc {
    vtty_width::Properties::get(c).insc()
}

/// The preposed (visual-position left) spacing vowels the terminal shapes.
///
/// `InSC` alone cannot separate these from the postposed vowels;
/// `Indic_Positional_Category` would, but it is not exposed by ICU4X yet, so
/// this small list stands in for `InPC::Left`.
#[inline]
#[must_use]
pub const fn is_preposed_vowel(c: char) -> bool {
    matches!(c,
        '\u{0E40}'..='\u{0E44}' | // Thai เ แ โ ใ ไ
        '\u{0EC0}'..='\u{0EC4}' | // Lao ເ ແ ໂ ໃ ໄ
        '\u{1031}' // Myanmar ေ
    )
}

/// How a char joins its base.
///
/// For chars whose `InSC` disagrees with the terminal's visual syllable
/// (script-specific overrides).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IndicJoin {
    /// Not an override.
    None,
    /// Joins the preceding base (postposed).
    Preceding,
    /// Joins the following base (preposed).
    Following,
}

/// The per-script overrides `InSC` cannot express.
#[inline]
#[must_use]
pub const fn indic_join_override(c: char) -> IndicJoin {
    match c {
        // Lao ອ (LO O) and ຽ (semivowel NYO) are `Consonant`/`ConsonantMedial`
        // in `InSC`, but act as postposed vowels in Lao.
        '\u{0EAD}' | '\u{0EBD}' => IndicJoin::Preceding,
        _ => IndicJoin::None,
    }
}
