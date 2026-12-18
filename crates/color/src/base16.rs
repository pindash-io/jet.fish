// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Base16 theme.
//!
//! Supplies the default foreground and background plus the baked 16-color ANSI
//! palette.

use vtty::rgba_to_u32;

/// The conventional default foreground (ANSI black, `0x100f0fff`).
pub const DEFAULT_FG: u32 = 0x10_0f_0f_ff;

/// The conventional default background (ANSI white, `0xfffcf0ff`); must stay
/// in sync with the GUI window clear color.
pub const DEFAULT_BG: u32 = 0xff_fc_f0_ff;

/// Returns the base16 theme colors, packed as `0xRRGGBBAA` (the baked
/// 16-color ANSI palette).
#[must_use]
pub const fn base16_palette() -> [u32; 16] {
    let palette = default_palette();
    let mut base = [0_u32; 16];
    let mut i = 0;
    while i < 16 {
        base[i] = rgba_to_u32(palette[i]);
        i += 1;
    }
    base
}

/// Returns the baked 16-color ANSI palette (compile-time constant).
#[inline]
const fn default_palette() -> [[f32; 4]; 16] {
    const DEFAULT: [[u8; 3]; 16] = [
        [0x10, 0x0f, 0x0f],
        [0xaf, 0x30, 0x29],
        [0x66, 0x80, 0x0b],
        [0xad, 0x83, 0x01],
        [0x20, 0x5e, 0xa6],
        [0xa0, 0x2f, 0x6f],
        [0x24, 0x83, 0x7b],
        [0xce, 0xcd, 0xc4],
        [0x6f, 0x6e, 0x69],
        [0xd1, 0x4d, 0x41],
        [0x87, 0x9a, 0x39],
        [0xd0, 0xa2, 0x15],
        [0x43, 0x85, 0xbe],
        [0xce, 0x5d, 0x97],
        [0x3a, 0xa9, 0x9f],
        [0xff, 0xfc, 0xf0],
    ];
    let mut palette = [[1.0_f32; 4]; 16];
    let mut i = 0;
    while i < 16 {
        palette[i][0] = DEFAULT[i][0] as f32 / 255.0;
        palette[i][1] = DEFAULT[i][1] as f32 / 255.0;
        palette[i][2] = DEFAULT[i][2] as f32 / 255.0;
        i += 1;
    }
    palette
}
