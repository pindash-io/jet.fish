// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph rasterization.

mod quad;
mod queue;
mod state;

pub use quad::{
    build_runs_into, prewarm_ascii_glyphs, rasterize_and_build_gpu_glyphs,
    rasterize_and_build_gpu_glyphs_into,
};
pub use state::Raster;
