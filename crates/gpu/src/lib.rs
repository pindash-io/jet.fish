// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! wgpu renderer.
//!
//! Vertex-buffer instancing over three pipelines (glyph, path, image), sampling
//! the RGBA8 atlas pages and a separate image atlas.
//!
//! # Examples
//!
//! [`grid_vscale`] reports the grid's vertical stretch, currently always 1.0:
//!
//! ```
//! use jetfish_gpu::grid_vscale;
//!
//! assert_eq!(grid_vscale(false, 0.0, 0.0, false, false), 1.0);
//! assert_eq!(grid_vscale(true, 0.0, 0.0, false, false), 1.0);
//! ```
//!
//! # Features
//!
//! - `hotpath`: per-call hotpath instrumentation.

#![forbid(unsafe_code)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Vertex packing converts scene counts and glyph indices to the u32 the GPU layout requires; buffers are bounded well below 2^32"
)]
#![allow(missing_debug_implementations, reason = "wgpu surfaces do not implement Debug")]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
pub mod config;
pub mod frame;
pub mod pipeline;
pub mod scroll;
mod state;
mod surface;

pub use config::msaa_samples;
pub use frame::{
    GlyphFrame, ImageCache, alt_grid_vscale, buf_hash, grid_vscale, post_tui_shift, upload_images,
};
pub use scroll::{ScrollAnchor, Scrollbar, YShift, anchored_scroll, snapped_scroll_max};
pub use state::{GpuState, SharedAtlas, SharedGpu};
pub use surface::{SurfaceRender, SurfaceView};
