// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rasterization configuration.

/// The emoji cell inset, a fraction of the cell width.
pub(crate) const EMOJI_CELL_INSET: f32 = 0.95;

/// The default atlas texture edge, square, power-of-two; one page is 1 MiB.
pub(crate) const ATLAS_SIZE: u16 = 512;

/// `pack_uv` packs the atlas origin into 14 bits.
const _: () = assert!(
    (1_u32 << 14) >= ATLAS_SIZE as u32,
    "the vertex build packs an atlas origin into 14 bits"
);
