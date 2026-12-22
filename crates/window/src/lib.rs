// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window, tab and split shell with the overlay scrollbar.
//!
//! Rendering is in `jetfish_gpu`: hosts implement `jetfish_engine::TextEngine`
//! to turn a layout into `jetfish_primitive::Primitive` quads, and the shared
//! glyph atlas is drained through `jetfish_text::Raster::drain`.
//!
//! # Features
//!
//! - `hotpath`: per-call hotpath instrumentation.

#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
use vtty::MouseButton;

mod app;
mod ipc;
mod keyboard;
mod notify;
mod platform;
pub(crate) mod surface;
pub mod utils;
mod window;

pub use app::App;
pub use ipc::{Ipc, NewWindowRequest};
pub use notify::notify;
pub(crate) use platform::menu;
pub(crate) use surface::{SharedConfig, TerminalSurface};
pub use window::{RenderConfig, SpawnRequest};

/// The shared test-engine stub.
///
/// An empty layout and a fixed font size. Every test mock implements
/// `Rendering` this way. The recording mocks add one facet on top.
#[cfg(test)]
macro_rules! stub_rendering {
    ($t:ty, $size:expr) => {
        impl jetfish_engine::Rendering for $t {
            fn layout(
                &mut self,
                _w: f32,
                _t: f32,
                _b: f32,
            ) -> jetfish_protocol::Result<jetfish_engine::GlyphBatch> {
                Ok(jetfish_engine::GlyphBatch::new(std::sync::Arc::new(Vec::new()), Vec::new()))
            }
            fn set_font_size(&mut self, _size: f32) {}
            fn font_size(&self) -> f32 {
                $size
            }
        }
    };
}

#[cfg(test)]
pub(crate) use stub_rendering;

/// The empty facets.
///
/// `Display`, `Theme` and `Host` have fully-defaulted methods.
#[cfg(test)]
macro_rules! stub_facets {
    ($t:ty) => {
        impl jetfish_engine::Display for $t {}
        impl jetfish_engine::Theme for $t {}
        impl jetfish_engine::Host for $t {}
    };
}

#[cfg(test)]
pub(crate) use stub_facets;
