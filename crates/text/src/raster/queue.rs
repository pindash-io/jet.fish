// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The drain: it rasterizes queued runs into the shared atlas and reports the
//! pages that changed. One coordinator calls it, so the atlas LRU stays serial.

use vello_cpu::{Glyph, RenderContext, RenderMode, Resources};

use jetfish_log::log;
use jetfish_protocol::Result;

use crate::collect::GlyphRunInfo;

use super::state::{Raster, shared_render_context};

/// Drain the raster queue into the shared atlas; returns true when anything
/// was rasterized.
#[fastrace::trace]
pub(super) fn drain() -> Result<bool> {
    let queued = Raster::shared().take_pending()?;
    if queued.is_empty() {
        return Ok(false);
    }
    log!("raster", "drain {} runs", queued.len());
    let mut ctx = shared_render_context().lock()?;
    let res = Raster::shared().resources();
    let mut res = res.lock()?;
    let dirty = rasterize_batch(&mut ctx, &mut res, &queued);
    let pc = res.pixmaps().map_or(0, |p| p.len());
    log!(
        "raster",
        "drain done runs={} pixmaps={pc} dirty={dirty:?}",
        queued.len()
    );
    Raster::shared().set_dirty_pages(dirty)?;
    drop(res);
    drop(ctx);
    Raster::shared().bump_generation();
    Ok(true)
}

/// Rasterize the queued runs into the atlas; return the dirty pages.
#[fastrace::trace]
fn rasterize_batch(
    ctx: &mut RenderContext,
    res: &mut Resources,
    queued: &[GlyphRunInfo],
) -> Vec<u32> {
    fill_glyphs(ctx, res, queued);
    {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent(
            "prepare_glyph_cache",
        );
        // OptimizeSpeed (u8) matches the reference renderer's bold glyphs.
        res.prepare_glyph_cache(RenderMode::OptimizeSpeed);
    }
    // LRU: `maintain` reclaims glyphs not probed in `max_entry_age` generations
    // (~68 s); probes refresh the serial, so live glyphs never evict. It also
    // drops the image registry's `Arc<Pixmap>` clones, so `prepare_glyph_cache`
    // can `Arc::get_mut` a page: skip a drain and the clones leak, then replay
    // panics.
    {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent(
            "maintain_glyph_cache",
        );
        res.maintain_glyph_cache();
    }
    collect_dirty_pages(res, queued).unwrap_or_default()
}

/// Fill the shared `RenderContext`'s measurement scene with the queued runs.
/// The scene is reset after each drain so outlines don't accumulate: the
/// atlas replays into its own render context.
fn fill_glyphs(
    ctx: &mut RenderContext,
    res: &mut Resources,
    queued: &[GlyphRunInfo],
) {
    let _span =
        fastrace::local::LocalSpan::enter_with_local_parent("fill_glyphs");
    for info in queued {
        // `glyph_run` already builds a `CpuGlyphRunBackend` and glifo defaults
        // hinting on, so only the atlas cache and the run's own facts are set.
        let _ = ctx
            .glyph_run(res, &info.font_data)
            .atlas_cache(true)
            .font_size(info.font_size)
            .normalized_coords(bytemuck::cast_slice(&info.coords))
            .fill_glyphs(info.glyphs.iter().map(|g| Glyph {
                id: g.id,
                x: g.pos.x,
                y: g.pos.y,
            }));
    }
    ctx.reset();
}

/// The atlas pages the newly-rasterized glyphs landed in (a miss became a hit),
/// or `None` when the atlas does not exist (never rasterized).
fn collect_dirty_pages(
    res: &mut Resources,
    queued: &[GlyphRunInfo],
) -> Option<Vec<u32>> {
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
