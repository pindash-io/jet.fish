// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The window shell, which owns windows, tabs, splits and the overlay
//! scrollbar; rendering is in `jetfish_gpu`. Hosts implement
//! `jetfish_engine::TextEngine` to turn a layout into
//! `jetfish_primitive::Primitive` quads, and the shared glyph atlas is drained
//! through `jetfish_text::Raster::drain`.
//!
//! # Features
//!
//! The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:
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

use vtty::MouseButton;

mod ipc;
mod keyboard;
mod menu;
mod platform;
pub(crate) mod surface;
pub mod utils;
mod window;

pub use ipc::{Ipc, NewWindowRequest};
pub(crate) use surface::{SharedConfig, TerminalSurface};
pub use window::{App, RenderConfig, SpawnRequest};

mod notify;
pub use notify::notify;

/// The shared test-engine stub.
///
/// An empty layout and a fixed font size. Every test mock implements
/// `Rendering` this way; the recording mocks add one facet on top.
#[cfg(test)]
macro_rules! stub_rendering {
    ($t:ty, $size:expr) => {
        impl jetfish_engine::Rendering for $t {
            fn layout(
                &mut self,
                _w: f32,
                _t: f32,
                _b: f32,
            ) -> jetfish_protocol::Result<(
                std::sync::Arc<Vec<jetfish_primitive::Primitive>>,
                Vec<std::sync::Arc<vello_cpu::Pixmap>>,
            )> {
                Ok((std::sync::Arc::new(Vec::new()), Vec::new()))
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

#[cfg(test)]
#[path = "../tests/lib/mod.rs"]
mod tests;
