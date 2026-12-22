// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Atlas drain.

use alloc::vec::Vec;

use jetfish_protocol::Result;
use log::info;
use vello_cpu::color::palette::css::BLACK;
use vello_cpu::kurbo::Affine;
use vello_cpu::{Glyph, RenderContext, RenderMode, Resources};

use super::state::{Raster, shared_render_context};
use crate::collect::GlyphRunInfo;

/// Drains the raster queue into the shared atlas.
///
/// Returns `true` if anything was rasterized.
#[fastrace::trace]
pub(super) fn drain(num_threads: u16) -> Result<bool> {
    let queued = Raster::shared().take_pending();
    if queued.is_empty() {
        return Ok(false);
    }
    info!(target: "raster", "drain {} runs", queued.len());
    let mut ctx = jetfish_globals::lock(shared_render_context(num_threads));
    let res = Raster::shared().resources();
    let mut res = jetfish_globals::lock(&res);
    let dirty = rasterize_batch(&mut ctx, &mut res, &queued);
    let pc = res.pixmaps().map_or(0, |p| p.len());
    info!(target: "raster",
        "drain done runs={} pixmaps={pc} dirty={dirty:?}",
        queued.len()
    );
    Raster::shared().set_dirty_pages(dirty);
    drop(res);
    drop(ctx);
    Raster::shared().bump_generation();
    Ok(true)
}

/// Rasterizes the queued runs into the atlas.
///
/// Returns the dirty pages.
#[fastrace::trace]
fn rasterize_batch(
    ctx: &mut RenderContext,
    res: &mut Resources,
    queued: &[GlyphRunInfo],
) -> Vec<u32> {
    fill_glyphs(ctx, res, queued);
    {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent("prepare_glyph_cache");
        // OptimizeSpeed matches the reference renderer's bold glyphs.
        res.prepare_glyph_cache(RenderMode::OptimizeSpeed);
    }
    // LRU: `maintain` reclaims unreferenced glyphs.
    {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent("maintain_glyph_cache");
        res.maintain_glyph_cache();
    }
    collect_dirty_pages(res, queued).unwrap_or_default()
}

/// Fills the shared `RenderContext`'s measurement scene with the queued runs,
/// then resets it.
fn fill_glyphs(ctx: &mut RenderContext, res: &mut Resources, queued: &[GlyphRunInfo]) {
    let _span = fastrace::local::LocalSpan::enter_with_local_parent("fill_glyphs");
    for info in queued {
        // `glyph_run` builds the hinted backend.
        let _ = ctx
            .glyph_run(res, &info.font_data, BLACK, Affine::IDENTITY, None)
            .atlas_cache(true)
            .font_size(info.font_size)
            .normalized_coords(bytemuck::cast_slice(&info.coords))
            .fill_glyphs(info.glyphs.iter().map(|g| Glyph { id: g.id, x: g.pos.x, y: g.pos.y }));
    }
    ctx.reset();
}

/// Returns the pages the new glyphs landed in, or `None` if the atlas was
/// never rasterized.
#[fastrace::trace]
fn collect_dirty_pages(res: &mut Resources, queued: &[GlyphRunInfo]) -> Option<Vec<u32>> {
    let atlas = res.glyph_atlas_mut()?;
    let mut dirty = Vec::new();
    for info in queued {
        let cache_key = info.cache_key();
        for g in info.glyphs.iter() {
            let key = info.glyph_key(&cache_key, g);
            if let Some(slot) = atlas.get(&key) {
                dirty.push(slot.page_index);
            }
        }
    }
    dirty.sort_unstable();
    dirty.dedup();
    Some(dirty)
}
