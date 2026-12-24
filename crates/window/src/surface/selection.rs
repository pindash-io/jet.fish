// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text-selection drag state.

use glam::Vec2;
use jetfish_engine::{CellPoint, SelectionKind};

use super::*;

/// The text-selection drag state.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SelectionState {
    pub(crate) anchor: Option<CellPoint>,
    pub(crate) active: Option<CellPoint>,
    pub(crate) rectangle: bool,
    /// The highlight span: cell grid or proportional glyph ink.
    pub(crate) kind: SelectionKind,
    /// The drag anchor's local x.
    pub(crate) drag_anchor_x: f32,
    /// The drag active edge's local x.
    pub(crate) drag_active_x: f32,
    pub(crate) alt_drag_anchor: Option<CellPoint>,
    pub(crate) alt_press_pos: Vec2,
    pub(crate) pending_cell_anchor: Option<CellPoint>,
    pub(crate) cell_press_pos: Vec2,
    pub(crate) mode: SelectionMode,
    pub(crate) selecting: bool,
}

impl SelectionState {
    pub(crate) fn new() -> Self {
        Self {
            anchor: None,
            active: None,
            rectangle: false,
            kind: SelectionKind::default(),
            drag_anchor_x: 0.0,
            drag_active_x: 0.0,
            alt_drag_anchor: None,
            alt_press_pos: Vec2::ZERO,
            pending_cell_anchor: None,
            cell_press_pos: Vec2::ZERO,
            mode: SelectionMode::Cell,
            selecting: false,
        }
    }

    /// Clears the live selection and any pending drag anchor.
    pub(crate) const fn reset(&mut self) {
        self.anchor = None;
        self.active = None;
        self.rectangle = false;
        self.mode = SelectionMode::Cell;
        self.selecting = false;
        self.alt_drag_anchor = None;
        self.pending_cell_anchor = None;
    }

    /// The engine-side selection model, a half-selection is `None`.
    pub(crate) const fn engine_state(&self) -> jetfish_engine::SelectionState {
        match (self.anchor, self.active) {
            (Some(anchor), Some(active)) if self.rectangle => {
                jetfish_engine::SelectionState::Rect { anchor, active }
            }
            (Some(anchor), Some(active)) => {
                jetfish_engine::SelectionState::Linear { anchor, active }
            }
            _ => jetfish_engine::SelectionState::None,
        }
    }
}

impl TerminalSurface {
    /// Copies the current text selection, keeping the highlight visible.
    pub(crate) fn copy_selection(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let (Some(a), Some(b)) = (self.selection.anchor, self.selection.active) else {
            return;
        };
        if a == b {
            return;
        }
        let text = if self.selection.rectangle {
            self.engine.selection_text_rectangle(a, b)
        } else {
            trim_copy(&self.engine.selection_text(a, b))
        };
        if !text.is_empty()
            && let Some(cb) = clipboard
        {
            let _ = cb.set_text(&text);
        }
    }

    /// The proportional x span of cells `[c0, c1)` on `row`, read from
    /// the rendered glyphs.
    pub(crate) fn proportional_selection_span(
        &self,
        row: usize,
        c0: u16,
        c1: u16,
        cw: f32,
    ) -> (f32, f32) {
        let ch = self.engine.cell_size().y.max(1.0);
        // One pass: collect the row's glyphs and the spacing-cell set the
        // 0-advance mark check needs.
        let mut glyphs = Vec::new();
        let mut spacing_cells = jetfish_protocol::HashSet::default();
        for g in self.cache.cached_glyphs.iter().filter_map(|p| p.glyph()) {
            if (g.pos.y / ch).floor() as usize != row {
                continue;
            }
            if !g.mono && g.advance > 0.0 {
                spacing_cells.insert(g.cell_col as usize);
            }
            glyphs.push(g);
        }
        let c0 = c0 as usize;
        let c1 = c1 as usize;
        // One pass: the min/max span over the selected glyphs.
        let span = glyphs
            .iter()
            .filter(|g| {
                let col = g.cell_col as usize;
                (col >= c0 && col < c1)
                    || (g.advance == 0.0
                        && col + 1 >= c0
                        && col + 1 < c1
                        && !spacing_cells.contains(&(col + 1)))
            })
            .filter(|g| g.size.x > 0.0)
            .fold(None, |acc: Option<(f32, f32)>, g| {
                let end = g.pos.x + g.size.x;
                Some(match acc {
                    Some((x0, x1)) => (x0.min(g.pos.x), x1.max(end)),
                    None => (g.pos.x, end),
                })
            });
        match span {
            Some((x0, x1)) => (x0, x1 - x0),
            None => (c0 as f32 * cw, (c1 - c0) as f32 * cw),
        }
    }

    /// Returns the x span of a live cell drag on `abs_line`.
    pub(crate) fn drag_selection_span(
        &self,
        abs_line: usize,
        s: CellPoint,
        e: CellPoint,
        s_is_anchor: bool,
        full: f32,
    ) -> (f32, f32) {
        let anchor_x = self.selection.drag_anchor_x.clamp(0.0, full);
        let active_x = self.selection.drag_active_x.clamp(0.0, full);
        // The top row starts at the press x, the bottom row ends at the mouse
        // x; dragging up-left swaps them.
        let (raw_sx, raw_ex) =
            if s_is_anchor { (anchor_x, active_x) } else { (active_x, anchor_x) };
        // Snap the edges to glyph boundaries; glyphs are stored in viewport
        // rows.
        let view_start = self.engine.viewport_start_line(self.scroll.y) as isize;
        let (sx, ex) = self.snap_drag_edges(
            raw_sx,
            raw_ex,
            s.line as isize - view_start,
            e.line as isize - view_start,
        );
        match (abs_line == s.line, abs_line == e.line) {
            (true, true) => (sx, (ex - sx).max(0.0)),    // single row
            (true, false) => (sx, (full - sx).max(0.0)), // first row
            (false, true) => (0.0, ex),                  // last row
            (false, false) => (0.0, full),               // middle row
        }
    }

    /// Snaps a drag edge `x` to the glyph boundary containing it, or the cell
    /// grid.
    #[cfg(test)]
    pub(crate) fn snap_drag_edge(&self, x: f32, row: isize, to_end: bool) -> f32 {
        let (start, end) = self.snap_drag_edges(x, x, row, row);
        if to_end { end } else { start }
    }

    /// Snaps two drag edges in one pass over the glyphs.
    fn snap_drag_edges(
        &self,
        start_x: f32,
        end_x: f32,
        start_row: isize,
        end_row: isize,
    ) -> (f32, f32) {
        let Vec2 { x: cw, y: ch } = self.engine.cell_size().max(Vec2::ONE);
        let (start, end) = self.cache.cached_glyphs.iter().filter_map(|p| p.glyph()).fold(
            (None, None),
            |(start, end), g| {
                let row = (g.pos.y / ch).floor() as isize;
                let origin = g.packed_end - g.advance;
                let start = match start {
                    None if row == start_row && origin <= start_x && start_x < g.packed_end => {
                        Some(origin)
                    }
                    _ => start,
                };
                let end = match end {
                    None if row == end_row && origin <= end_x && end_x < g.packed_end => {
                        Some(g.packed_end)
                    }
                    _ => end,
                };
                (start, end)
            },
        );
        let start = start.unwrap_or_else(|| (start_x / cw).floor() * cw);
        let end = end.unwrap_or_else(|| ((end_x / cw).floor() + 1.0) * cw);
        (start, end)
    }

    /// Returns the selection-highlight rects in viewport coordinates.
    pub(crate) fn selection_rects(&self) -> Vec<Primitive> {
        let (Some(a), Some(b)) = (self.selection.anchor, self.selection.active) else {
            return Vec::new();
        };
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        // Whether the top-left point `s` is the drag anchor.
        let s_is_anchor = a <= b;
        let Vec2 { x: cw, y: ch } = self.engine.cell_size().max(Vec2::ONE);
        let viewport_w = self.inner_size(self.size).x;
        // `floor` matches `cells_for_extent`; `ceil` would widen one cell past
        // the right edge.
        let viewport_cols = (viewport_w / cw).floor().max(1.0) as u16;
        let view_start = self.engine.viewport_start_line(self.scroll.y);
        let viewport_rows = self.engine.rows();
        // The `OSC 19` override or the default selection blue.
        let color = self.engine.highlight_bg().unwrap_or([0.2, 0.45, 0.9, 0.35]);
        let mut rects = Vec::new();
        for abs_line in s.line..=e.line {
            // Only fully-visible rows are emitted.
            let row = abs_line as isize - view_start as isize;
            if row < 0 {
                continue; // entirely above the viewport
            }
            if row >= viewport_rows as isize {
                break; // entirely below the viewport
            }
            let (c0, c1) = if self.selection.rectangle {
                (s.col.min(e.col), s.col.max(e.col).saturating_add(1))
            } else {
                // `u16::MAX` is the triple-click full-line sentinel.
                let full = e.col == u16::MAX;
                if full {
                    (0, viewport_cols)
                } else {
                    match (abs_line == s.line, abs_line == e.line) {
                        (true, true) => (s.col, e.col.saturating_add(1)), // single row
                        (true, false) => (s.col, viewport_cols),          // first row
                        (false, true) => (0, e.col.saturating_add(1)),    // last row
                        (false, false) => (0, viewport_cols),             // middle row
                    }
                }
            };
            let y = row as f32 * ch;
            // Row selection aligns to the cell grid; text selection hugs the
            // glyph ink.
            let (x, w) = if self.selection.rectangle || self.selection.kind == SelectionKind::Row {
                (c0 as f32 * cw, (c1 - c0) as f32 * cw)
            } else if self.selection.mode == SelectionMode::Cell {
                self.drag_selection_span(abs_line, s, e, s_is_anchor, viewport_cols as f32 * cw)
            } else {
                self.proportional_selection_span(row as usize, c0, c1, cw)
            };
            rects.push(Primitive::solid(x, y, w, ch, vtty::rgba_to_u32(color)));
        }
        log::trace!(target:
            "selection",
            "rects={} anchor={:?} active={:?} view_start={} rows={} first=({}, {})",
            rects.len(),
            self.selection.anchor,
            self.selection.active,
            view_start,
            viewport_rows,
            rects.first().map_or(0.0, |p| p.pos().x),
            rects.first().map_or(0.0, |p| p.size().x),
        );
        rects
    }

    /// Returns `true` if the platform's link-click modifier is held: Cmd on
    /// macOS, Alt elsewhere.
    pub(crate) const fn link_modifier_pressed(&self) -> bool {
        crate::platform::link_modifier(self.input.modifiers)
    }

    /// Recomputes the `Option+hover` `OSC 8` hyperlink.
    pub(crate) fn update_hover_hyperlink(&mut self) {
        let alt = self.link_modifier_pressed();
        let cursor = self.input.cursor;
        let local = self.local_cursor(cursor.x, cursor.y);
        let cell = self.cell_at_viewport(cursor.x, cursor.y);
        let abs_line = self.engine.viewport_start_line(self.scroll.y) + cell.y as usize;
        let hover = if alt {
            self.engine.hyperlink_cell_at(abs_line, cell.x as usize).map(|(uri, _id)| uri)
        } else {
            None
        };
        if alt {
            log::trace!(target:
                "hover",
                "cursor=({:.1},{:.1}) local=({:.1},{:.1}) scroll={:.1} cell=({},{}) abs={} hover={:?}",
                cursor.x,
                cursor.y,
                local.x,
                local.y,
                self.scroll.y,
                cell.x,
                cell.y,
                abs_line,
                hover,
            );
        }
        if self.engine.set_hover_link(hover.as_deref(), abs_line, cell.x as usize) {
            self.request_redraw();
        }
        // `Option+hover` over a link shows the click/pointer cursor.
        self.window.set_cursor(if hover.is_some() {
            winit::cursor::CursorIcon::Pointer
        } else {
            winit::cursor::CursorIcon::Default
        });
    }
}
