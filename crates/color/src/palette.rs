// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Dynamic terminal color palette, addressed by [`vtty::ColorId`].
//!
//! RGB truecolors are interned on insertion.

use hashbrown::HashMap;
use smallvec::SmallVec;
use vtty::{ColorId, DEFAULT_BG_ID, DEFAULT_FG_ID, rgba_to_u32, u32_to_rgba};

use crate::base16::{DEFAULT_BG, DEFAULT_FG, base16_palette};
use crate::theme::{ColorPair, Colors, Defaults};
use crate::xterm::{generate_256_palette, standard_xterm_extended};

/// The number of overridable xterm entries.
///
/// 16 base16 + 240 extended. The two reserved default ids
/// [`DEFAULT_FG_ID`] and [`DEFAULT_BG_ID`] follow.
const XTERM_ENTRIES: usize = 256;

/// The default palette entries.
///
/// 16 base16 + 240 xterm extended + 2 unset defaults, computed at compile
/// time.
pub const DEFAULT_PALETTE: [u32; XTERM_ENTRIES + 2] = {
    let mut palette = [0_u32; XTERM_ENTRIES + 2];
    let (base16, tail) = palette.split_at_mut(16);
    base16.copy_from_slice(&base16_palette());
    let (xterm_extended, _) = tail.split_at_mut(240);
    xterm_extended.copy_from_slice(&standard_xterm_extended());
    // Entries 256 and 257, the default fg and bg, stay unset at 0.
    palette
};

/// A process-wide dynamic palette.
///
/// Addressed as `0..=255` for xterm colors, `256`/`257` for the default fg/bg, and
/// 258 and up for interned RGB truecolors.
#[derive(Debug, Clone)]
pub struct Palette {
    /// The packed `0xRRGGBBAA` entries.
    ///
    /// 256 xterm + 2 defaults inline. Interned RGBs spill to the heap.
    entries: SmallVec<u32, 258>,
    /// The RGB-to-id map, exact and collision-free.
    intern: HashMap<u32, u16>,
    /// The themed default colors, set by `OSC 10/11`.
    ///
    /// `None` uses the engine default.
    default_colors: Colors<Option<u32>>,
    /// The `OSC 4` override mask, one bit per overridable entry.
    mask: [u64; 4],
}

impl Palette {
    /// Creates a palette holding the standard 256-color xterm cube, with
    /// unset defaults.
    ///
    /// # Examples
    ///
    /// ```
    /// use jetfish_color::Palette;
    ///
    /// let palette = Palette::new();
    /// assert!(palette.is_default());
    /// assert_eq!(palette.default_fg(), None);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: SmallVec::from(DEFAULT_PALETTE),
            intern: HashMap::default(),
            default_colors: Colors::default(),
            mask: [0; 4],
        }
    }

    /// Regenerates the `16..256` extended palette from base16 + fg/bg,
    /// preserving the `OSC 4` override mask.
    ///
    /// Returns early if the palette somehow holds fewer than 16 entries, which
    /// [`Self::new`] rules out.
    pub fn regenerate_from_theme(&mut self, harmonious: bool) {
        let Some(base16) = self.entries.first_chunk::<16>() else {
            return;
        };
        let bg = self.default_colors.bg.unwrap_or(DEFAULT_BG);
        let fg = self.default_colors.fg.unwrap_or(DEFAULT_FG);
        let generated = generate_256_palette(base16, bg, fg, harmonious);
        for (idx, &g) in generated.iter().enumerate().skip(16) {
            if !self.mask_get(idx) {
                self.entries[idx] = g;
            }
        }
    }

    #[inline]
    const fn mask_get(&self, idx: usize) -> bool {
        (self.mask[idx >> 6] >> (idx & 63)) & 1 == 1
    }

    #[inline]
    const fn mask_set(&mut self, idx: usize) {
        self.mask[idx >> 6] |= 1_u64 << (idx & 63);
    }

    #[inline]
    const fn mask_unset(&mut self, idx: usize) {
        self.mask[idx >> 6] &= !(1_u64 << (idx & 63));
    }

    /// Interns an RGB truecolor, returning its deduplicated id.
    ///
    /// The id space is `u16`. When full, returns [`DEFAULT_FG_ID`] rather than
    /// wrapping an id.
    #[must_use]
    #[inline]
    pub fn insert_rgb(&mut self, rgb: u32) -> ColorId {
        if self.entries.len() > u16::MAX as usize {
            return DEFAULT_FG_ID;
        }
        let id = self.intern.entry(rgb).or_insert_with(|| {
            let id = self.entries.len() as u16;
            self.entries.push(rgb);
            id
        });
        ColorId(*id)
    }

    /// Resolves an id to packed `0xRRGGBBAA`.
    ///
    /// The default ids fall back to the themed defaults, then the engine
    /// defaults.
    #[must_use]
    #[inline]
    pub fn resolve(&self, id: ColorId, engine_fg: u32, engine_bg: u32) -> u32 {
        match id {
            DEFAULT_FG_ID => self.default_colors.fg.unwrap_or(engine_fg),
            DEFAULT_BG_ID => self.default_colors.bg.unwrap_or(engine_bg),
            ColorId(id) => self.entries.get(id as usize).copied().unwrap_or(0),
        }
    }

    /// Resolves a palette id to a packed `0xRRGGBBAA`.
    ///
    /// Falls back to `engine_fg`/`engine_bg` for the reserved default ids.
    #[must_use]
    #[inline]
    pub fn resolve_packed(&self, id: ColorId, engine_fg: [f32; 4], engine_bg: [f32; 4]) -> u32 {
        self.resolve(id, rgba_to_u32(engine_fg), rgba_to_u32(engine_bg))
    }

    /// Resolves a palette id to `[r, g, b, a]`.
    ///
    /// Falls back to `engine_fg`/`engine_bg` for the reserved default ids.
    #[must_use]
    #[inline]
    pub fn resolve_rgba(&self, id: ColorId, engine_fg: [f32; 4], engine_bg: [f32; 4]) -> [f32; 4] {
        u32_to_rgba(self.resolve(id, rgba_to_u32(engine_fg), rgba_to_u32(engine_bg)))
    }

    /// Returns the raw entry for an id.
    ///
    /// Defaults resolve to `None` until themed.
    #[must_use]
    #[inline]
    pub fn get(&self, id: ColorId) -> Option<u32> {
        self.entries.get(id.0 as usize).copied()
    }

    /// Returns the entry's 24-bit RGB with the alpha dropped. An unset id
    /// returns 0.
    ///
    /// The kitty `U=1` placeholder packs an image/placement id into this value.
    #[must_use]
    #[inline]
    pub fn rgb(&self, id: ColorId) -> u32 {
        self.get(id).map_or(0, |c| c >> 8)
    }

    /// Returns the raw entries, each packed `0xRRGGBBAA`.
    #[must_use]
    #[inline]
    pub fn entries(&self) -> &[u32] {
        &self.entries
    }

    /// Returns the themed default foreground, set by `OSC 10`.
    #[must_use]
    #[inline]
    pub const fn default_fg(&self) -> Option<u32> {
        self.default_colors.fg
    }

    /// Returns the themed default background, set by `OSC 11`.
    #[must_use]
    #[inline]
    pub const fn default_bg(&self) -> Option<u32> {
        self.default_colors.bg
    }

    /// Resolves the default fg/bg pair, falling back to `defaults`.
    #[must_use]
    #[inline]
    pub const fn default_pair(&self, defaults: &Defaults) -> ColorPair {
        ColorPair::new(
            match self.default_colors.fg {
                Some(fg) => fg,
                None => defaults.fg,
            },
            match self.default_colors.bg {
                Some(bg) => bg,
                None => defaults.bg,
            },
        )
    }

    /// Replaces the theme's 16 base16 ANSI colors wholesale.
    ///
    /// Unlike `OSC 4` these are theme defaults, so the user-override mask
    /// stays untouched.
    pub fn set_ansi(&mut self, ansi: &[u32; 16]) {
        let Some(base16) = self.entries.first_chunk_mut::<16>() else {
            return;
        };
        base16.copy_from_slice(ansi);
    }

    /// Overrides an xterm palette entry via `OSC 4`.
    ///
    /// Out-of-range is ignored. The override is recorded in the mask so
    /// regeneration preserves it.
    pub fn set_entry(&mut self, idx: usize, rgb: u32) {
        if idx >= XTERM_ENTRIES {
            return;
        }
        self.entries[idx] = rgb;
        self.mask_set(idx);
    }

    /// Resets one xterm palette entry to its baked default via `OSC 104;N`.
    pub fn reset_entry(&mut self, idx: usize) {
        if idx >= XTERM_ENTRIES {
            return;
        }
        self.entries[idx] = DEFAULT_PALETTE[idx];
        self.mask_unset(idx);
    }

    /// Resets all xterm entries to their baked defaults.
    ///
    /// Drops interned truecolors via `OSC 104`. The `OSC 10/11` defaults are
    /// untouched.
    pub fn reset(&mut self) {
        self.entries.truncate(DEFAULT_PALETTE.len());
        self.entries.copy_from_slice(&DEFAULT_PALETTE);
        self.intern.clear();
        self.mask = [0; 4];
    }

    /// Sets the themed default foreground via `OSC 10`.
    pub const fn set_default_fg(&mut self, rgb: Option<u32>) {
        self.default_colors.fg = rgb;
    }

    /// Sets the themed default background via `OSC 11`.
    pub const fn set_default_bg(&mut self, rgb: Option<u32>) {
        self.default_colors.bg = rgb;
    }

    /// Returns `true` when no truecolor has been interned.
    ///
    /// The palette holds only the 256 xterm colors and the two defaults.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        self.entries.len() == DEFAULT_PALETTE.len()
    }
}

impl Default for Palette {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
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
}
