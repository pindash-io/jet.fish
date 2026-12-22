// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! App-level rendering and spawn configuration.

use compact_str::CompactString;
use jetfish_color::Theme;
use jetfish_engine::Engine;
use jetfish_geometry::{Font, Padding};
use jetfish_protocol::Result;
use smallvec::SmallVec;

/// The app-level rendering configuration shared by every surface.
#[derive(Clone, Copy, Debug)]
pub struct RenderConfig {
    /// The rendering mode, pipeline variant.
    pub mode: u32,
    /// The background clear color (RGBA).
    pub bg_color: [f32; 4],
    /// The window padding, top/right/bottom/left in logical px.
    pub padding: Padding,
}

impl Default for RenderConfig {
    #[inline]
    fn default() -> Self {
        Self { mode: 0, bg_color: [0.0, 0.0, 0.0, 1.0], padding: Padding::ZERO }
    }
}

/// The per-surface spawn inputs.
#[derive(Clone, Debug)]
pub struct SpawnRequest {
    /// The physical-to-logical pixel scale.
    pub scale_factor: f32,
    /// The active pane's `OSC 7` working directory, if any.
    pub cwd: Option<std::path::PathBuf>,
    /// The command to run instead of the shell, program + args.
    pub command: Option<SmallVec<CompactString, 4>>,
}

impl SpawnRequest {
    /// Creates a request with only the scale factor.
    pub(crate) const fn with_scale(scale_factor: f32) -> Self {
        Self { scale_factor, cwd: None, command: None }
    }
}

/// The fresh-engine spawner for a new surface.
pub(crate) type EngineFactory = dyn FnMut(SpawnRequest, &Theme, &Font) -> Result<Engine>;
