// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Layout collection and glyph rasterization.
//!
//! A parley layout to GPU glyph primitives.

use std::sync::Mutex;

use glam::Vec2;
use jetfish_geometry::Font;
use jetfish_primitive::Primitive;
use jetfish_protocol::Result;
use jetfish_text::{ColorBrush, FontManager, Raster, build_runs_into};
use parley::{Alignment, AlignmentOptions, FontWeight, Layout, LineHeight, StyleProperty};
use vello_cpu::Resources;

/// Rasterizes a layout into GPU glyph primitives.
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

/// Appends `layout`'s glyphs to `out`.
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
    let runs =
        crate::collect::collect_glyph_runs(layout, viewport_top, viewport_bottom, cjk_cell_w, text)
            .collect::<Result<Vec<_>>>()?;
    // The resolved line height, physical px: parley's natural line height,
    // not a hardcoded 1.2×. It sizes the cell the glyphs fit into.
    let line_height = layout.lines().next().map_or(cjk_cell_w * 1.2, |l| l.metrics().line_height);
    build_runs_into(out, res, &runs, maintain_cache, Vec2::new(cjk_cell_w, line_height))
}

/// Enqueues the printable ASCII glyphs.
///
/// # Errors
///
/// Returns an error if the layout lock is poisoned or a glyph
/// run cannot be collected.
pub fn prewarm_ascii_glyphs(font_bytes: &[u8], font: Font) -> Result<()> {
    const PRINTABLE: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";
    let fs = font.size * font.scale_factor;
    let cell_w = FontManager::monospace_advance(font_bytes, fs).ceil();
    let cell_h = FontManager::natural_line_height(font_bytes, fs).ceil();
    if cell_w <= 0.0 || cell_h <= 0.0 {
        return Ok(());
    }

    let mut font_context = FontManager::shared().context();

    let layout_cx = Raster::shared().layout_context();
    let mut layout_cx = jetfish_globals::lock(&layout_cx);
    let families = FontManager::font_families(&font);
    let font_family = parley::FontFamily::from(families.as_slice());
    let mut builder =
        layout_cx.ranged_builder(&mut font_context, PRINTABLE, font.scale_factor, true);
    builder.push_default(font_family);
    builder.push_default(FontWeight::new(font.weight));
    builder.push_default(StyleProperty::FontSize(font.size));
    builder.push_default(LineHeight::Absolute(cell_h / font.scale_factor));
    builder.push_default(StyleProperty::Brush(ColorBrush::WHITE));
    let mut layout = builder.build(PRINTABLE);
    layout.break_all_lines(None);
    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
    let runs = crate::collect::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, PRINTABLE)
        .collect::<Result<Vec<_>>>()?;
    let mut out = Vec::new();
    let res = Raster::shared().resources();
    build_runs_into(&mut out, &res, &runs, false, Vec2::new(cell_w, cell_h))?;
    // Rasterize now, on this background thread, so the first render's drain
    // finds the ASCII glyphs warm. `enqueue` alone would leave them pending
    // until the main thread's first drain, defeating the prewarm.
    Raster::shared().drain(1)?;
    Ok(())
}
