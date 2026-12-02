// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! App-level rendering and spawn configuration.

use compact_str::CompactString;
use smallvec::SmallVec;

use jetfish_geometry::Padding;
use jetfish_protocol::Result;

use jetfish_engine::Engine;

/// App-level rendering configuration shared by every surface.
#[derive(Clone, Copy, Debug)]
pub struct RenderConfig {
    /// Rendering mode (pipeline variant).
    pub render_mode: u32,
    /// Whether the grid is laid out bottom-up.
    pub bottom_up: bool,
    /// Background clear color (RGBA).
    pub bg_color: [f32; 4],
    /// Gamma correction factors (RGBA).
    pub gamma: [f32; 4],
    /// Window padding (top/right/bottom/left) in logical px.
    pub padding: Padding,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            render_mode: 0,
            bottom_up: false,
            bg_color: [0.0, 0.0, 0.0, 1.0],
            gamma: [1.0; 4],
            padding: Padding::ZERO,
        }
    }
}

/// Per-surface spawn inputs.
///
/// The window's scale factor, the pane's cwd, and an optional command
/// override.
#[derive(Clone, Debug)]
pub struct SpawnRequest {
    /// Physical-to-logical pixel scale.
    pub scale_factor: f32,
    /// The active pane's OSC 7 working directory, if any.
    pub cwd: Option<std::path::PathBuf>,
    /// Command to run instead of the shell (program + args).
    pub command: Option<SmallVec<CompactString, 4>>,
}

impl SpawnRequest {
    /// A bare request with no cwd or command override.
    pub(crate) const fn with_scale(scale_factor: f32) -> Self {
        Self {
            scale_factor,
            cwd: None,
            command: None,
        }
    }
}

/// Spawns a fresh engine for a new surface.
pub(crate) type EngineFactory = dyn FnMut(SpawnRequest) -> Result<Engine>;
