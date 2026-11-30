// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Layout to quads.

use std::sync::Mutex;

use glam::{I16Vec2, U16Vec2, Vec2};
use glifo::atlas::GlyphCacheKey;
use vello_cpu::Resources;

use jetfish_protocol::Result;

use crate::collect::{GlyphRunInfo, PositionedGlyph};
use crate::font::FontManager;
use crate::glyph::fill::{GlyphFill, Rect, fill_scale};
use crate::glyph::fit::GlyphMode;
use crate::glyph::geom::GlyphGeom;
use crate::{GlyphPrimitive, Primitive};

use super::state::Raster;

/// Rasterize a layout's glyph runs and build their GPU quads into the shared
/// atlas, keeping the LRU cache alive.
#[fastrace::trace]
/// Collect the runs' glyphs into `out`; the ones to rasterize are returned
/// (every run on a `maintain_cache` pass).
pub fn build_runs_into(
    out: &mut Vec<Primitive>,
    res: &Mutex<Resources>,
    runs: &[GlyphRunInfo],
    maintain_cache: bool,
    cell: Vec2,
) -> Result<bool> {
    let _span =
        fastrace::local::LocalSpan::enter_with_local_parent("build_runs_into");
    let enqueue = {
        let res = &mut *res.lock()?;
        match res.glyph_atlas_mut() {
            // Never rasterized: every run misses.
            None => runs.to_vec(),
            Some(atlas) => {
                // Sequential: the caller passes 1–3 runs per line, so rayon
                // would only add a per-line spawn plus per-glyph lock
                // contention.
                let mut enqueue = Vec::new();
                // Ink top of the last base glyph on the line, used to lift
                // 0-cell marks above a full-height base. Reset per line.
                let mut last_base_top = 0.0_f32;
                let mut last_baseline = f32::NAN;
                for info in runs {
                    if info.baseline != last_baseline {
                        last_baseline = info.baseline;
                        last_base_top = 0.0;
                    }
                    let mut run_glyphs = Vec::with_capacity(info.glyphs.len());
                    let mut missed = false;
                    let cache_key = info.cache_key();
                    for g in info.glyphs.iter() {
                        missed |= build_glyph(
                            info,
                            &cache_key,
                            g,
                            cell,
                            atlas,
                            &mut last_base_top,
                            &mut run_glyphs,
                        );
                    }
                    if missed {
                        // A run missing any glyph is enqueued whole, its
                        // partial glyphs dropped: drawing the partial leaves
                        // gaps until the run moves to fresh slots.
                        enqueue.push(info.clone());
                    } else {
                        out.extend(run_glyphs);
                        if maintain_cache {
                            // `maintain_cache` (first call / font-size change)
                            // re-rasterizes every run even when the atlas is
                            // warm (the slots have the wrong size), so the hit
                            // is also enqueued.
                            enqueue.push(info.clone());
                        }
                    }
                }
                enqueue
            }
        }
    };

    // Enqueue after releasing the atlas lock: the drain takes it.
    let had_missing = !enqueue.is_empty();
    Raster::shared().enqueue(enqueue)?;
    Ok(had_missing)
}

fn build_glyph(
    info: &GlyphRunInfo,
    cache_key: &GlyphCacheKey,
    g: &PositionedGlyph,
    cell: Vec2,
    atlas: &mut glifo::GlyphAtlas,
    last_base_top: &mut f32,
    out: &mut Vec<Primitive>,
) -> bool {
    // Block fills draw whole-pixel rects instead of the rasterized glyph.
    if let Some(GlyphFill::Rects(rects)) =
        char::from_u32(g.block_char).map(GlyphFill::new)
    {
        build_fill_rects(info, g, rects, cell, last_base_top, out);
        return false;
    }
    let key = info.glyph_key(cache_key, g);
    match atlas.get(&key) {
        Some(slot) => {
            build_atlas_glyph(info, g, slot, cell, last_base_top, out);
            false
        }
        None => true,
    }
}

fn build_fill_rects(
    info: &GlyphRunInfo,
    g: &PositionedGlyph,
    rects: &'static [Rect],
    cell: Vec2,
    last_base_top: &mut f32,
    out: &mut Vec<Primitive>,
) {
    let chh = cell.y.ceil();
    out.extend(rects.iter().map(|&(fx, fy, fw, fh)| {
        Primitive::solid(
            g.pos.x + fx * cell.x,
            fy * chh,
            fw * cell.x,
            fh * chh,
            info.brush_color,
        )
    }));
    if g.cells > 0 {
        *last_base_top = 0.0;
    }
}

fn build_atlas_glyph(
    info: &GlyphRunInfo,
    g: &PositionedGlyph,
    slot: glifo::AtlasSlot,
    cell: Vec2,
    last_base_top: &mut f32,
    out: &mut Vec<Primitive>,
) {
    // The ZWSP breaker shapes as a blank 0-cell glyph (no ink): skip it.
    if g.cells == 0 && slot.height == 0 {
        return;
    }
    let cell = Vec2::new(cell.x, cell.y.ceil());
    let mode = GlyphMode::new(g.kind, g.cells);
    let fill = mode.fill(|| {
        fill_scale(
            info.font_data.as_ref(),
            info.font_size,
            g.id,
            info.block_ascent,
        )
    });
    let scale =
        mode.scale(cell, U16Vec2::new(slot.width, slot.height), || {
            FontManager::glyph_ink_bounds(
                info.font_data.as_ref(),
                info.font_size,
                g.id,
            )
            .map_or(slot.height as f32, |(_, y0, _, y1)| y1 - y0)
        });
    let origin = GlyphGeom {
        pos: g.pos,
        baseline: info.baseline,
        bearing: I16Vec2::new(slot.bearing_x, slot.bearing_y),
        scale,
        slot: U16Vec2::new(slot.width, slot.height),
        cell,
        fill,
        last_base_top: *last_base_top,
    }
    .origin(mode);

    if g.cells > 0 {
        *last_base_top = origin.y;
    }
    out.push(Primitive::Glyph(GlyphPrimitive::new(
        origin,
        Vec2::new(slot.width as f32 * scale, slot.height as f32 * scale),
        slot.bearing_x as f32,
        U16Vec2::new(slot.x, slot.y),
        U16Vec2::new(slot.width, slot.height),
        info.brush_color,
        info.glyph_kind(),
        slot.page_index,
    )));
}
