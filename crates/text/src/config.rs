// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rasterization configuration: the atlas size and the emoji cell inset.

/// Emoji cell inset (fraction of the cell width) so emoji don't touch their
/// neighbours.
pub(crate) const EMOJI_CELL_INSET: f32 = 0.95;

/// Default atlas texture edge (square, power-of-two). One 512 page is 1 MiB,
/// so the terminal's glyph set needs only a few pages.
pub(crate) const ATLAS_SIZE: u16 = 512;

/// The vertex build packs an atlas origin into 14 bits per coordinate; a page
/// wider than this would spill into the neighbouring field. The image atlas
/// uses the same layout, and images are scaled down into it.
const _: () = assert!(
    (1_u32 << 14) >= ATLAS_SIZE as u32,
    "the vertex build packs an atlas origin into 14 bits"
);
