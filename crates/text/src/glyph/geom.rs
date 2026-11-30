// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-glyph geometry.

use glam::{I16Vec2, U16Vec2, Vec2};

use super::fill::FillScale;
use super::fit::{GlyphMode, HAlign, VAlign};

/// The per-glyph geometry the origin formula reads.
#[derive(Clone, Copy)]
pub(crate) struct GlyphGeom {
    pub(crate) pos: Vec2,
    pub(crate) baseline: f32,
    pub(crate) bearing: I16Vec2,
    pub(crate) scale: f32,
    pub(crate) slot: U16Vec2,
    pub(crate) cell: Vec2,
    pub(crate) fill: Option<FillScale>,
    pub(crate) last_base_top: f32,
}

impl GlyphGeom {
    /// The scaled ink's origin (top-left) in the line's local space.
    #[must_use]
    #[inline]
    pub(crate) const fn origin(self, mode: GlyphMode) -> Vec2 {
        self.place(mode.h, mode.v)
    }

    /// The origin for one axis rule each: horizontal, then vertical. The
    /// tests drive the axes apart, the mode picks both.
    pub(crate) const fn place(self, h: HAlign, v: VAlign) -> Vec2 {
        let Self {
            pos,
            baseline,
            bearing,
            scale,
            slot,
            cell,
            fill,
            last_base_top,
        } = self;
        let x = match h {
            HAlign::Center { cells, snap } => {
                let cx = pos.x
                    + (((cells as f32).max(1.0) * cell.x)
                        - slot.x as f32 * scale)
                        .max(0.0)
                        / 2.0;
                if snap { cx.round() } else { cx }
            }
            HAlign::Bearing => pos.x + bearing.x as f32,
            HAlign::Block => match fill {
                Some(f) if bearing.x < 0 => pos.x - f.offset.x,
                Some(_) => pos.x + bearing.x as f32,
                None => pos.x,
            },
        };
        let y = match v {
            VAlign::Center => (pos.y - baseline
                + (cell.y - slot.y as f32 * scale) * 0.5)
                .round(),
            VAlign::Baseline => pos.y + bearing.y as f32 * scale,
            VAlign::Block => match fill {
                Some(f) => pos.y - baseline + f.top - f.offset.y,
                None => pos.y - baseline,
            },
            VAlign::Mark => {
                // Snap the thin stroke to the pixel grid. An above mark is
                // lifted to the base's ink top; an overlay mark (U+0334..=U+0338)
                // centers over it.
                let mark_top = pos.y + bearing.y as f32;
                let is_overlay = slot.y as f32 * scale > cell.y * 0.4;
                if bearing.y < 0 && !is_overlay {
                    let mark_bottom = mark_top + slot.y as f32;
                    (mark_top - (mark_bottom - last_base_top).max(0.0))
                        .round()
                        .max(0.0)
                } else {
                    mark_top.round().max(0.0)
                }
            }
        };
        Vec2::new(x, y)
    }
}
