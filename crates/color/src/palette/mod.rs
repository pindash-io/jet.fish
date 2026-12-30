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
/// Addressed as `0..=255` for xterm colors, `256`/`257` for the default fg/bg,
/// and `258..` for interned RGB truecolors.
#[derive(Debug, Clone)]
pub struct Palette {
    /// The packed `0xRRGGBBAA` entries.
    entries: SmallVec<u32, 258>,
    /// The RGB-to-id map, exact and collision-free.
    intern: HashMap<u32, u16>,
    /// The last interned RGB and its id, a one-entry cache for repeated colors.
    last: Option<(u32, u16)>,
    /// The themed default colors, set by `OSC 10/11`.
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
            last: None,
            default_colors: Colors::default(),
            mask: [0; 4],
        }
    }

    /// Regenerates the `16..256` extended palette from base16 + fg/bg,
    /// preserving the `OSC 4` override mask.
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
    #[must_use]
    #[inline]
    pub fn insert_rgb(&mut self, rgb: u32) -> ColorId {
        if self.entries.len() > u16::MAX as usize {
            return DEFAULT_FG_ID;
        }
        if let Some((last_rgb, id)) = self.last
            && last_rgb == rgb
        {
            return ColorId(id);
        }
        let id = self.intern.entry(rgb).or_insert_with(|| {
            let id = self.entries.len() as u16;
            self.entries.push(rgb);
            id
        });
        self.last = Some((rgb, *id));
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
            ColorId(id) => self.entries.get(id as usize).copied().unwrap_or_default(),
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

    /// Returns the entry's 24-bit RGB with the alpha dropped.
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
    /// Unlike `OSC 4` these are theme defaults.
    pub fn set_ansi(&mut self, ansi: &[u32; 16]) {
        let Some(base16) = self.entries.first_chunk_mut::<16>() else {
            return;
        };
        base16.copy_from_slice(ansi);
    }

    /// Overrides an xterm palette entry via `OSC 4`.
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
    pub fn reset(&mut self) {
        self.entries.truncate(DEFAULT_PALETTE.len());
        self.entries.copy_from_slice(&DEFAULT_PALETTE);
        self.intern.clear();
        self.last = None;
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
mod tests;
