// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The cell-screen backend.

use glam::U16Vec2;

use jetfish_engine::{Engine, ScreenBackend, SpawnConfig};
use jetfish_geometry::Font;
use jetfish_protocol::Result;
use vtty::CursorStyle;

use crate::CellTerm;

/// Cell-render configuration for a new surface.
#[derive(Debug)]
pub struct CellConfig {
    /// Grid size in columns/rows.
    pub grid: U16Vec2,
    /// The resolved font metrics (family is the primary mono font).
    pub font: Font,
    /// Initial cursor style.
    pub cursor_style: CursorStyle,
}

/// The cell-grid screen backend.
#[derive(Debug)]
pub struct CellBackend {
    /// The cell render config for the surface.
    pub config: CellConfig,
}

impl ScreenBackend for CellBackend {
    fn spawn(&self, config: &SpawnConfig<'_>) -> Result<Engine> {
        Ok(Box::new(CellTerm::new(&self.config, config)?))
    }
}
