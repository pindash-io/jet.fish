// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph rasterization: the shared `Raster` state, the drain that rasterizes
//! queued runs into the atlas, and the atlas probe that turns a hit into
//! `Primitive` quads.
//!
//! `state` holds the one process-wide instance; `queue` owns everything that
//! touches it serially; `quad` is the pure layout-to-quads half.

mod quad;
mod queue;
mod state;

pub use quad::{
    build_runs_into, prewarm_ascii_glyphs, rasterize_and_build_gpu_glyphs,
    rasterize_and_build_gpu_glyphs_into,
};
pub use state::Raster;
