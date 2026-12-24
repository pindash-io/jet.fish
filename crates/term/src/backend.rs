// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-screen backend.

use glam::U16Vec2;
use jetfish_engine::{Engine, ScreenBackend, SpawnConfig};
use jetfish_geometry::Font;
use jetfish_protocol::Result;
use jetfish_shell::TerminalInfo;
use vtty::CursorStyle;

use crate::CellTerm;

/// The cell-render configuration for a new surface.
#[derive(Debug)]
pub struct CellConfig {
    /// The grid size in columns/rows.
    pub grid: U16Vec2,
    /// The resolved font metrics and primary mono family.
    pub font: Font,
    /// The initial cursor style.
    pub cursor_style: CursorStyle,
    /// The terminal identity for `XTVERSION` / `XTGETTCAP` replies.
    pub info: TerminalInfo,
}

impl CellConfig {
    /// Creates a cell-render config from its parts.
    #[must_use]
    pub const fn new(
        grid: U16Vec2,
        font: Font,
        cursor_style: CursorStyle,
        info: TerminalInfo,
    ) -> Self {
        Self { grid, font, cursor_style, info }
    }
}

/// The cell-grid screen backend.
#[derive(Debug)]
pub struct CellBackend {
    /// The cell-render config for the surface.
    config: CellConfig,
}

impl CellBackend {
    /// Creates a cell-grid backend from a [`CellConfig`].
    #[must_use]
    pub const fn new(config: CellConfig) -> Self {
        Self { config }
    }
}

impl ScreenBackend for CellBackend {
    fn spawn(&self, config: &SpawnConfig<'_>) -> Result<Engine> {
        Ok(Box::new(CellTerm::try_new(&self.config, config)?))
    }
}
