// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Geometry facet.
//!
//! Scroll extent, grid size, resize, viewport and scroll-anchor mapping.

use glam::{U16Vec2, UVec2, Vec2};
use jetfish_geometry::ScrollAnchor;
use jetfish_protocol::CellPoint;

use super::Rendering;

/// A facet that reports the scroll extent and grid size.
///
/// Maps a viewport point to a cell and a cell to a reflow-invariant anchor.
pub trait Geometry: Rendering {
    /// Returns the total scrollable height.
    fn full_height(&self) -> f32 {
        0.0
    }

    /// Returns the raw buffer height.
    ///
    /// Every line, including trailing blanks, for the bottom-anchor
    /// `content_overflows` flag.
    fn raw_full_height(&self) -> f32 {
        self.full_height()
    }

    /// Returns the cursor's absolute row across the full scrollback.
    ///
    /// Archived + in-buffer, in cell units.
    fn cursor_abs_row(&self) -> f32 {
        0.0
    }

    /// Returns the preferred viewport size.
    fn preferred_size(&self) -> UVec2 {
        UVec2::ZERO
    }

    /// Handles a window resize.
    fn resize(&mut self, _size: Vec2) {}

    /// Scrolls anchor during a resize.
    fn resize_anchor(&self) -> ScrollAnchor {
        ScrollAnchor::Auto
    }

    /// Maps a local pixel to a cell.
    fn cell_at(&self, local: Vec2, scroll_px: f32) -> U16Vec2 {
        let cell_size = self.cell_size().max(Vec2::ONE);
        let cell = jetfish_geometry::px_to_cells_floor(local, cell_size).as_u16vec2();
        let scroll_lines = (scroll_px / cell_size.y).floor().max(0.0) as u16;
        cell.saturating_add(U16Vec2::new(0, scroll_lines))
    }

    /// Returns the cursor's cell.
    fn cursor_cell(&self) -> U16Vec2 {
        U16Vec2::ZERO
    }

    /// Returns the cursor's width in cells.
    fn cursor_width(&self) -> u16 {
        1
    }

    /// Returns the absolute line at the viewport top.
    ///
    /// Anchors a drag selection to content so the highlight follows the text
    /// on scroll.
    fn viewport_start_line(&self, _scroll_px: f32) -> usize {
        0
    }

    /// Maps a physical cell to a reflow-invariant logical anchor.
    fn logical_anchor(&self, cell: CellPoint) -> (u32, usize) {
        (cell.col as u32, cell.line)
    }

    /// Maps a logical anchor to a physical cell.
    fn physical_anchor(&self, logical: (u32, usize)) -> CellPoint {
        CellPoint { col: logical.0 as u16, line: logical.1 }
    }
}
