// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The process-wide raster state: one `Raster`, and the scratch
//! `RenderContext` that rasterizes into the shared atlas.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use parley::LayoutContext;
use vello_cpu::{RenderContext, Resources};

use jetfish_protocol::Result;

use crate::collect::{ColorBrush, GlyphRunInfo};
use crate::config::ATLAS_SIZE;

/// The process-wide glyph raster state: one instance shared by every engine.
#[allow(missing_debug_implementations, reason = "LayoutContext is not Debug")]
pub struct Raster {
    resources: Arc<Mutex<Resources>>,
    layout_context: Arc<Mutex<LayoutContext<ColorBrush>>>,
    /// Bumped on every drain; the window re-uploads when it changes.
    generation: AtomicU64,
    /// Atlas pages dirtied by the last drain; the window uploads just these.
    dirty_pages: Mutex<Vec<u32>>,
    /// Runs the atlas probe enqueued; one coordinator drains them, keeping
    /// the atlas LRU serial monotonic across surfaces.
    pending: Mutex<Vec<GlyphRunInfo>>,
}

impl Raster {
    /// The shared raster, initialized once on first use.
    #[must_use]
    pub fn shared() -> &'static Self {
        static RASTER: OnceLock<Raster> = OnceLock::new();
        RASTER.get_or_init(|| Self {
            resources: Arc::new(Mutex::new(Resources::new_with_atlas_config(
                glifo::AtlasConfig {
                    atlas_size: (ATLAS_SIZE, ATLAS_SIZE),
                    ..glifo::AtlasConfig::default()
                },
            ))),
            layout_context: Arc::new(Mutex::new(LayoutContext::new())),
            generation: AtomicU64::new(0),
            dirty_pages: Mutex::new(Vec::new()),
            pending: Mutex::new(Vec::new()),
        })
    }

    /// The shared glyph atlas resources.
    #[must_use]
    pub fn resources(&self) -> Arc<Mutex<Resources>> {
        self.resources.clone()
    }

    /// The shared parley layout context.
    #[must_use]
    pub fn layout_context(&self) -> Arc<Mutex<LayoutContext<ColorBrush>>> {
        self.layout_context.clone()
    }

    /// The current atlas generation (bumps every drain).
    #[must_use]
    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Take and clear the dirty pages from the last drain.
    pub fn take_dirty_pages(&self) -> Result<Vec<u32>> {
        let mut pages = self.dirty_pages.lock()?;
        Ok(core::mem::take(&mut *pages))
    }

    /// True when rasterization runs are pending.
    pub fn pending(&self) -> Result<bool> {
        Ok(!self.pending.lock()?.is_empty())
    }

    /// Drain pending runs; true when anything was rasterized.
    ///
    /// One coordinator (the main thread) drains, so the atlas LRU stays
    /// serial monotonic across surfaces.
    pub fn drain(&self) -> Result<bool> {
        super::queue::drain()
    }

    pub(crate) fn enqueue(&self, runs: Vec<GlyphRunInfo>) -> Result<()> {
        if runs.is_empty() {
            return Ok(());
        }
        self.pending.lock()?.extend(runs);
        Ok(())
    }

    pub(crate) fn take_pending(&self) -> Result<Vec<GlyphRunInfo>> {
        let mut pending = self.pending.lock()?;
        Ok(core::mem::take(&mut *pending))
    }

    pub(crate) fn bump_generation(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn set_dirty_pages(&self, pages: Vec<u32>) -> Result<()> {
        *self.dirty_pages.lock()? = pages;
        Ok(())
    }
}

/// The scratch `RenderContext` the drain rasterizes into.
pub(crate) fn shared_render_context() -> &'static Mutex<RenderContext> {
    static RC: OnceLock<Mutex<RenderContext>> = OnceLock::new();
    RC.get_or_init(|| {
        // Leave one core for the UI and cap at 4: every rasterizer thread
        // barrier-syncs, so extra E-cores only slow each barrier.
        let num_threads =
            jetfish_protocol::env_usize("JETFISH_RASTER_THREADS").map_or_else(
                || {
                    std::thread::available_parallelism().map_or(1, |n| {
                        n.get().saturating_sub(1).clamp(1, 4) as u16
                    })
                },
                |n| n.min(jetfish_protocol::MAX_THREAD_OVERRIDE) as u16,
            );
        Mutex::new(RenderContext::new_with(
            ATLAS_SIZE,
            ATLAS_SIZE,
            vello_cpu::RenderSettings {
                level: vello_cpu::Level::new(),
                num_threads,
            },
        ))
    })
}
