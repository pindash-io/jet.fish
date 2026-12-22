// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Palette tests.

use super::*;

#[test]
fn default_is_standard_xterm_extended() {
    let p = Palette::new();
    assert_eq!(&p.entries[0..16], &base16_palette()[..]);
    assert_eq!(&p.entries[16..256], &standard_xterm_extended()[..]);
}

#[test]
fn set_entry_overrides_without_regenerating() {
    let mut p = Palette::new();
    p.set_entry(1, 0x00ff00);
    assert_eq!(p.entries[1], 0x00ff00);
    // Overriding a base16 entry leaves the extended palette untouched.
    assert_eq!(p.entries[16], standard_xterm_extended()[0]);
}

#[test]
fn reset_entry_restores_baked_default() {
    let mut p = Palette::new();
    p.set_entry(1, 0x00ff00);
    p.reset_entry(1);
    assert_eq!(p.entries[1], base16_palette()[1]);
}

#[test]
fn reset_restores_standard_palette() {
    let mut p = Palette::new();
    let original = p.entries.clone();
    p.set_entry(1, 0x00ff00);
    p.set_default_bg(Some(0x000000));
    p.reset();
    assert_eq!(p.entries, original);
}

#[test]
fn reset_preserves_default_fg_bg() {
    let mut p = Palette::new();
    p.set_default_fg(Some(0x123456));
    p.set_default_bg(Some(0x654321));
    p.set_entry(1, 0x00ff00);
    p.reset();
    // `OSC 104` resets palette entries, but not the `OSC 10/11` defaults.
    assert_eq!(p.entries[1], base16_palette()[1]);
    assert_eq!(p.default_fg(), Some(0x123456));
    assert_eq!(p.default_bg(), Some(0x654321));
    // `OSC 110/111` clear them.
    p.set_default_fg(None);
    p.set_default_bg(None);
    assert_eq!(p.default_fg(), None);
    assert_eq!(p.default_bg(), None);
}

#[test]
fn regenerate_from_theme_uses_color256() {
    let mut p = Palette::new();
    let standard_corner = p.entries[16]; // standard cube (0,0,0) is black
    p.regenerate_from_theme(false);
    // color256 anchors the dark corner to the default cream bg, not black.
    assert_ne!(p.entries[16], standard_corner);
    assert_eq!(&p.entries[0..16], &base16_palette()[..]);
}

#[test]
fn osc4_tracks_user_overrides() {
    let mut p = Palette::new();
    assert!(!p.mask_get(1));
    p.set_entry(1, 0x00ff00);
    assert!(p.mask_get(1));
    p.reset_entry(1);
    assert!(!p.mask_get(1));
    p.set_entry(200, 0x123456);
    assert!(p.mask_get(200));
    p.reset();
    assert!(!p.mask_get(200));
}

#[test]
fn regenerate_preserves_user_set_extended_entries() {
    let mut p = Palette::new();
    // User sets an extended entry via `OSC 4`.
    p.set_entry(100, 0x123456);
    let standard_corner = p.entries[16];
    p.regenerate_from_theme(false);
    // The masked, user-set entry survives regeneration.
    assert_eq!(p.entries[100], 0x123456);
    // An unmasked entry is regenerated.
    assert_ne!(p.entries[16], standard_corner);
}

#[test]
fn insert_rgb_dedups_repeated_colors() {
    let mut p = Palette::new();
    let a = p.insert_rgb(0x112233);
    let b = p.insert_rgb(0x112233);
    assert_eq!(a, b, "repeated RGB must reuse its id");
    assert_ne!(a, p.insert_rgb(0x445566), "distinct RGBs get distinct ids");
    // The exact map is collision-free. A low-bit-colliding RGB is a distinct
    // entry, so re-inserting `a` still hits.
    let colliding = p.insert_rgb(0x112233 + 8192);
    assert_ne!(a, colliding);
    assert_eq!(a, p.insert_rgb(0x112233));
}

#[test]
fn reset_clears_interned_truecolors() {
    let mut p = Palette::new();
    let id = p.insert_rgb(0x112233);
    assert_eq!(p.get(id), Some(0x112233));
    p.reset();
    // After reset the truecolor entries are gone; re-inserting starts
    // over from the first interned id.
    assert!(p.is_default());
    assert_eq!(p.insert_rgb(0x112233), ColorId(258));
}

#[test]
fn resolve_falls_back_from_themed_to_engine() {
    let mut p = Palette::new();
    let (engine_fg, engine_bg) = (0x11223344, 0x55667788);
    // When unthemed, the engine defaults win.
    assert_eq!(p.resolve(DEFAULT_FG_ID, engine_fg, engine_bg), engine_fg);
    assert_eq!(p.resolve(DEFAULT_BG_ID, engine_fg, engine_bg), engine_bg);
    // After `OSC 10/11`, the themed values win, and a plain id is not
    // affected by either.
    p.set_default_fg(Some(0x00ff00ff));
    p.set_default_bg(Some(0x0000ffff));
    assert_eq!(p.resolve(DEFAULT_FG_ID, engine_fg, engine_bg), 0x00ff00ff);
    assert_eq!(p.resolve(DEFAULT_BG_ID, engine_fg, engine_bg), 0x0000ffff);
    assert_eq!(p.resolve(ColorId(1), engine_fg, engine_bg), p.entries[1]);
}

#[test]
fn resolve_returns_interned_truecolor() {
    let mut p = Palette::new();
    let id = p.insert_rgb(0x112233ff);
    assert_eq!(p.resolve(id, 0, 0), 0x112233ff);
}

#[test]
fn rgb_drops_alpha_and_is_zero_for_an_unset_id() {
    let mut p = Palette::new();
    p.set_entry(2, 0x12_34_56_78);
    assert_eq!(p.rgb(ColorId(2)), 0x00_12_34_56);
    // Past the end, `get` is `None`, so `rgb` is 0 rather than a panic.
    assert_eq!(p.rgb(ColorId(u16::MAX)), 0);
}

#[test]
fn a_fresh_palette_is_default_until_a_truecolor_is_interned() {
    let mut p = Palette::new();
    assert!(p.is_default(), "the 256 xterm colors and 2 defaults do not count");
    assert_eq!(p.entries.len(), 258);
    let _ = p.insert_rgb(0xabcdef00);
    assert!(!p.is_default());
    assert_eq!(p.entries.len(), 259);
}

#[test]
fn out_of_range_overrides_are_ignored() {
    let mut p = Palette::new();
    p.set_entry(XTERM_ENTRIES, 0x00ff00ff);
    p.reset_entry(XTERM_ENTRIES);
    assert_eq!(p.entries[XTERM_ENTRIES], 0);
}

#[test]
fn set_ansi_does_not_clear_the_osc4_mask() {
    let mut p = Palette::new();
    p.set_entry(1, 0x00ff00ff);
    let mut ansi = base16_palette();
    ansi[1] = 0x0000ffff;
    p.set_ansi(&ansi);
    assert_eq!(p.entries[1], 0x0000ffff, "the theme replaced the entry");
    // The `OSC 4` override is still recorded.
    assert!(p.mask_get(1));
}

#[test]
fn the_truecolor_space_stops_at_u16_max() {
    let mut p = Palette::new();
    // Every distinct color interns. The id space is `u16`, so the last
    // insert that fits must not wrap.
    let room = u16::MAX as usize + 1 - DEFAULT_PALETTE.len();
    for i in 0..room {
        let _ = p.insert_rgb(u32::from(i as u16) << 8);
    }
    assert_eq!(p.entries.len(), u16::MAX as usize + 1);
    assert_eq!(p.insert_rgb(0xdead_be00), DEFAULT_FG_ID, "no id left");
    assert_eq!(p.entries.len(), u16::MAX as usize + 1, "the entry is not appended");
}
