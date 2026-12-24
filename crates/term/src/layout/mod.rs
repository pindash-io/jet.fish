// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid rendering.
//!
//! Turn one line's cells into a styled `(text, spans)` pair, shape it,
//! rasterize, and assemble glyph quads.

use core::hash::{Hash, Hasher};
use core::range::Range;

use glam::Vec2;
use jetfish_color::ColorPair;
use jetfish_engine::tuning::{
    CURSOR_BAR_WIDTH, CURSOR_HOLLOW_BORDER_WIDTH, CURSOR_UNDERLINE_HEIGHT,
};
use jetfish_engine::{Rendering, Rgba};
use jetfish_geometry::ScrollAnchor;
use jetfish_globals::Phase;
use jetfish_layout::helpers::*;
use jetfish_layout::{build_line_layout, collect_glyph_runs, visible_range_for};
use jetfish_line::{Cell, Line, Materialized, is_wide_lead};
use jetfish_primitive::{CURSOR_PAGE, GlyphPrimitive, PathShape, Primitive};
use jetfish_protocol::{HashSet, Result, new_hasher};
use jetfish_style::Attrs;
use jetfish_text::{Raster, build_runs_into};
use vtty::{ColorId, CursorStyle, SgrFlags, UnderlineStyle, u32_to_rgba};

use super::{CellTerm, LayoutKey, LineGlyphs, LineShape, SelectionState};

impl CellTerm {
    /// Resolves a cell's effective fg/bg pair against the viewport defaults.
    #[inline]
    pub(crate) fn resolve_pair(&self, attrs: Attrs, geom: &ViewGeom) -> ColorPair {
        self.0.state.resolve_pair(&attrs, geom.default_fg, geom.default_bg)
    }

    /// Resolves a color id against the viewport defaults, as `[r,g,b,a]`.
    #[inline]
    pub(crate) fn resolve_color(&self, id: ColorId, geom: &ViewGeom) -> Rgba {
        u32_to_rgba(self.0.state.active_palette().resolve(id, geom.default_fg, geom.default_bg))
    }
}

thread_local! {
    static SHAPE_MISSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Takes and resets the shape-miss counter, test instrumentation.
#[must_use]
pub fn take_shape_misses() -> u64 {
    SHAPE_MISSES.with(|c| c.replace(0))
}

/// A layout pass's viewport geometry.
///
/// Visible line range, the sub-cell scroll fractions, and the
/// resolved default colors.
#[derive(Clone, Copy)]
pub(crate) struct ViewGeom {
    pub(crate) cell_w: f32,
    pub(crate) cell_h: f32,
    pub(crate) rows: usize,
    pub(crate) atlas_gen: u64,
    pub(crate) scroll_lines: i64,
    pub(crate) first_abs: usize,
    pub(crate) last_abs: usize,
    pub(crate) default_fg: u32,
    pub(crate) default_bg: u32,
    pub(crate) cursor_col: usize,
    pub(crate) cursor_abs: usize,
}

impl ViewGeom {
    /// The x offset of a column, snapped to a whole pixel.
    #[inline]
    pub(crate) fn col_x(&self, col: usize) -> f32 {
        (col as f32 * self.cell_w).round()
    }

    /// The y offset of an absolute line within the viewport, snapped to a
    /// whole pixel.
    #[inline]
    pub(crate) fn row_y(&self, abs: usize) -> f32 {
        ((abs as isize - self.first_abs as isize) as f32 * self.cell_h).round()
    }

    /// The width of `cells` cells, in pixels.
    #[inline]
    pub(crate) fn cell_width(&self, cells: usize) -> f32 {
        cells as f32 * self.cell_w
    }
}

/// The per-frame render accumulation.
///
/// Glyph, background, and decoration quads plus the reusable
/// per-cell color tables.
pub(crate) struct RenderState<'a> {
    pub(crate) glyphs: &'a mut Vec<Primitive>,
    pub(crate) bgs: &'a mut Vec<Primitive>,
    pub(crate) decorations: &'a mut Vec<Primitive>,
    pub(crate) fg_map: ColorMap,
    pub(crate) bg_map: ColorMap,
    pub(crate) resolved: Vec<ColorPair>,
    pub(crate) cells: Materialized,
    pub(crate) spans_builder: CellSpansBuilder,
    pub(crate) had_missing: bool,
}

pub(crate) mod cursor;
pub(crate) mod line;
pub(crate) mod viewport;

/// Moves a primitive down by `y`, the visual-row offset.
#[inline]
pub(super) fn shift_y(mut prim: Primitive, y: f32) -> Primitive {
    let pos = prim.pos();
    prim.set_pos(pos.with_y(pos.y + y));
    prim
}

/// Computes the packed per-cell left boundaries on `row_glyphs`.
pub(super) fn packed_cell_boundaries(
    row_glyphs: &[&GlyphPrimitive],
    total_cells: usize,
    cell_w: f32,
) -> Vec<f32> {
    let mut boundary: Vec<f32> = (0..=total_cells).map(|i| i as f32 * cell_w).collect();
    // The spacing-sign cell columns, so the 0-advance-mark pass below skips
    // them; collected in the same sweep that updates the boundary.
    let mut spacing_cells: HashSet<usize> = HashSet::default();
    for g in row_glyphs.iter().filter(|g| !g.mono && g.advance > 0.0) {
        spacing_cells.insert(g.cell_col as usize);
        let lead = g.cell_col as usize;
        if g.cells == 0 {
            // A 0-cell spacing sign, Khmer `ោ` extends its base's packed
            // end without overwriting the base's origin.
            if lead < total_cells {
                boundary[lead + 1] = g.packed_end;
            }
        } else {
            let cells = g.cells.max(1) as usize;
            let origin = g.packed_end - g.advance;
            let per_cell = g.advance / cells as f32;
            for i in 0..cells {
                let ci = lead + i;
                if ci <= total_cells {
                    boundary[ci] = origin + i as f32 * per_cell;
                }
            }
            if lead + cells <= total_cells {
                boundary[lead + cells] = g.packed_end;
            }
        }
    }
    // A 0-advance mark whose char is the next empty cell, a coeng subscript, pins
    // that cell to the mark's ink.
    for g in row_glyphs.iter().filter(|g| g.mono && g.advance == 0.0 && g.packed_end > g.pos.x) {
        let ci = g.cell_col as usize + 1;
        if ci <= total_cells && !spacing_cells.contains(&ci) {
            boundary[ci] = boundary[ci].min(g.pos.x);
        }
    }
    // Gap cells left at the grid, an absorbed mark after the last glyph that
    // covers it, lower to the following packed boundary so the cursor never jumps
    // back from the grid to a packed glyph.
    for i in (1..=total_cells).rev() {
        if boundary[i] < boundary[i - 1] {
            boundary[i - 1] = boundary[i];
        }
    }
    boundary
}
