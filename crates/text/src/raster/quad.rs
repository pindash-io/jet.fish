// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The layout half: walk parley's runs, probe the atlas per glyph, and emit
//! `Primitive` quads, enqueueing whatever the atlas is missing.

use std::sync::Mutex;

use glam::{I16Vec2, U16Vec2, Vec2};
use glifo::atlas::GlyphCacheKey;
use parley::{
    Alignment, AlignmentOptions, FontWeight, Layout, LineHeight, StyleProperty,
};
use rayon::prelude::*;
use vello_cpu::Resources;

use jetfish_protocol::Font;
use jetfish_protocol::Result;

use crate::collect::{
    ColorBrush, GlyphRunInfo, PositionedGlyph, collect_glyph_runs,
};
use crate::font::FontManager;
use crate::glyph::fill::{GlyphFill, Rect, fill_scale};
use crate::glyph::fit::{GlyphFit, GlyphMode};
use crate::glyph::geom::GlyphGeom;
use crate::{GlyphPrimitive, Primitive};

use super::state::Raster;

/// Rasterize a layout's glyph runs and build their GPU quads into the shared
/// atlas, keeping the LRU cache alive.
#[fastrace::trace]
pub fn rasterize_and_build_gpu_glyphs(
    layout: &Layout<ColorBrush>,
    res: &Mutex<Resources>,
    maintain_cache: bool,
    viewport_top: f32,
    viewport_bottom: f32,
    cjk_cell_w: f32,
    text: &str,
) -> Result<(Vec<Primitive>, bool)> {
    let mut out = Vec::new();
    let had_missing = rasterize_and_build_gpu_glyphs_into(
        &mut out,
        res,
        layout,
        maintain_cache,
        viewport_top,
        viewport_bottom,
        cjk_cell_w,
        text,
    )?;
    Ok((out, had_missing))
}

/// Append the glyphs of `layout` into `out` (reused across the per-line loop;
/// the caller's final page sort covers the ordering). Returns whether any run
/// missed the atlas (enqueued for rasterization).
#[fastrace::trace]
pub fn rasterize_and_build_gpu_glyphs_into(
    out: &mut Vec<Primitive>,
    res: &Mutex<Resources>,
    layout: &Layout<ColorBrush>,
    maintain_cache: bool,
    viewport_top: f32,
    viewport_bottom: f32,
    cjk_cell_w: f32,
    text: &str,
) -> Result<bool> {
    let runs = collect_glyph_runs(
        layout,
        viewport_top,
        viewport_bottom,
        cjk_cell_w,
        text,
    )
    .collect::<Result<Vec<_>>>()?;
    // The resolved line height (physical px): parley's natural line height,
    // not a hardcoded 1.2×. It sizes the cell the glyphs fit into.
    let line_height = layout
        .lines()
        .next()
        .map_or(cjk_cell_w * 1.2, |l| l.metrics().line_height);
    build_runs_into(
        out,
        res,
        &runs,
        maintain_cache,
        Vec2::new(cjk_cell_w, line_height),
    )
}

/// Build the cached glyphs of the collected runs into `out`. Runs that miss
/// (or, on a `maintain_cache` pass, every run) are returned for the raster
/// queue.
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
                        // A run missing any glyph is enqueued whole and its
                        // partial glyphs dropped: drawing the partial leaves
                        // gaps until the next pass moves the whole run to
                        // fresh slots.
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

    // Hand the enqueued runs to the main-thread rasterizer (after releasing
    // the atlas lock). The bool reports whether anything was enqueued.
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
    let fill = if mode.fit == GlyphFit::Fill {
        fill_scale(
            info.font_data.as_ref(),
            info.font_size,
            g.id,
            info.block_ascent,
        )
    } else {
        None
    };
    let scale = if mode.fit == GlyphFit::UniformHeight {
        let ink_h = FontManager::glyph_ink_bounds(
            info.font_data.as_ref(),
            info.font_size,
            g.id,
        )
        .map_or(slot.height as f32, |(_, y0, _, y1)| y1 - y0);
        cell.y / ink_h.max(1.0)
    } else {
        mode.fit.scale(
            mode.h.span(),
            cell,
            U16Vec2::new(slot.width, slot.height),
        )
    };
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
    .origin(mode.h, mode.v);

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

/// Enqueue the printable ASCII glyphs so the first layout is not cold-atlas.
pub fn prewarm_ascii_glyphs(font_bytes: &[u8], font: Font) -> Result<()> {
    const PRINTABLE: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";
    let fs = font.size * font.scale_factor;
    let cell_w = FontManager::monospace_advance(font_bytes, fs).ceil();
    let cell_h = FontManager::natural_line_height(font_bytes, fs).ceil();
    if cell_w <= 0.0 || cell_h <= 0.0 {
        return Ok(());
    }

    // Use the shared context (loaded + registered once) instead of a
    // throwaway one that re-scans system fonts.
    let mut font_context = FontManager::shared().context();

    let layout_cx = Raster::shared().layout_context();
    let mut layout_cx = layout_cx.lock()?;
    let families = FontManager::font_families(&font);
    let font_family = parley::FontFamily::from(families.as_slice());
    let mut builder = layout_cx.ranged_builder(
        &mut font_context,
        PRINTABLE,
        font.scale_factor,
        true,
    );
    builder.push_default(font_family);
    builder.push_default(FontWeight::new(font.weight));
    builder.push_default(StyleProperty::FontSize(font.size));
    builder.push_default(LineHeight::Absolute(cell_h / font.scale_factor));
    builder.push_default(StyleProperty::Brush(ColorBrush::WHITE));
    let mut layout = builder.build(PRINTABLE);
    layout.break_all_lines(None);
    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
    let runs =
        collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, PRINTABLE)
            .collect::<Result<Vec<_>>>()?;
    let mut out = Vec::new();
    let res = Raster::shared().resources();
    build_runs_into(&mut out, &res, &runs, false, Vec2::new(cell_w, cell_h))?;
    Ok(())
}
