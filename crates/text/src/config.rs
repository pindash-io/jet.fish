// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rasterization configuration.

/// Emoji cell inset (fraction of the cell width) so emoji don't touch their
/// neighbours.
pub(crate) const EMOJI_CELL_INSET: f32 = 0.95;

/// Default atlas texture edge (square, power-of-two). One 512 page is 1 MiB,
/// so the terminal's glyph set needs only a few pages.
pub(crate) const ATLAS_SIZE: u16 = 512;

/// `pack_uv` gives an atlas origin 14 bits per coordinate, so a wider page
/// would spill into the next field.
const _: () = assert!(
    (1_u32 << 14) >= ATLAS_SIZE as u32,
    "the vertex build packs an atlas origin into 14 bits"
);
