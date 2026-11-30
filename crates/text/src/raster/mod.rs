// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph rasterization.

mod quad;
mod queue;
mod state;

pub use quad::build_runs_into;
pub use state::Raster;
