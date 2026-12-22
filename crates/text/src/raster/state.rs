// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared raster state.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use jetfish_protocol::Result;
use parley::LayoutContext;
use vello_cpu::{AtlasConfig, MemorySettings, RenderContext, Resources};

use crate::collect::{ColorBrush, GlyphRunInfo};
use crate::config::ATLAS_SIZE;

/// The process-wide glyph raster state.
#[expect(missing_debug_implementations, reason = "LayoutContext is not Debug")]
pub struct Raster {
    resources: Arc<Mutex<Resources>>,
    layout_context: Arc<Mutex<LayoutContext<ColorBrush>>>,
    /// The generation, bumped on every drain.
    generation: AtomicU64,
    /// The atlas pages dirtied by the last drain.
    dirty_pages: Mutex<Vec<u32>>,
    /// The runs the atlas probe enqueued, drained by one coordinator.
    pending: Mutex<Vec<GlyphRunInfo>>,
}

impl Raster {
    /// Returns the shared raster, initialized once on first use.
    #[must_use]
    pub fn shared() -> &'static Self {
        static RASTER: OnceLock<Raster> = OnceLock::new();
        RASTER.get_or_init(|| Self {
            resources: Arc::new(Mutex::new(Resources::default().with_memory_settings(
                MemorySettings {
                    glyph_atlas_config: AtlasConfig {
                        atlas_size: (ATLAS_SIZE, ATLAS_SIZE),
                        ..AtlasConfig::default()
                    },
                },
            ))),
            layout_context: Arc::new(Mutex::new(LayoutContext::new())),
            generation: AtomicU64::new(0),
            dirty_pages: Mutex::new(Vec::new()),
            pending: Mutex::new(Vec::new()),
        })
    }

    /// Returns the shared glyph atlas resources.
    #[must_use]
    pub fn resources(&self) -> Arc<Mutex<Resources>> {
        self.resources.clone()
    }

    /// Returns the shared parley layout context.
    #[must_use]
    pub fn layout_context(&self) -> Arc<Mutex<LayoutContext<ColorBrush>>> {
        self.layout_context.clone()
    }

    /// Returns the current atlas generation, bumps every drain.
    #[must_use]
    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Takes and clears the dirty pages from the last drain.
    pub fn take_dirty_pages(&self) -> Vec<u32> {
        let mut pages = jetfish_globals::lock(&self.dirty_pages);
        core::mem::take(&mut *pages)
    }

    /// Returns `true` if rasterization runs are pending.
    pub fn pending(&self) -> bool {
        !jetfish_globals::lock(&self.pending).is_empty()
    }

    /// Drains the pending runs.
    ///
    /// Returns `true` if anything rasterized. The caller supplies the thread
    /// count.
    pub fn drain(&self, num_threads: u16) -> Result<bool> {
        super::queue::drain(num_threads)
    }

    pub(crate) fn enqueue(&self, runs: Vec<GlyphRunInfo>) {
        if runs.is_empty() {
            return;
        }
        jetfish_globals::lock(&self.pending).extend(runs);
    }

    pub(crate) fn take_pending(&self) -> Vec<GlyphRunInfo> {
        let mut pending = jetfish_globals::lock(&self.pending);
        core::mem::take(&mut *pending)
    }

    pub(crate) fn bump_generation(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn set_dirty_pages(&self, pages: Vec<u32>) {
        *jetfish_globals::lock(&self.dirty_pages) = pages;
    }
}

/// Returns the scratch `RenderContext`.
pub(crate) fn shared_render_context(num_threads: u16) -> &'static Mutex<RenderContext> {
    static RC: OnceLock<Mutex<RenderContext>> = OnceLock::new();
    RC.get_or_init(|| {
        Mutex::new(RenderContext::new_with(
            ATLAS_SIZE,
            ATLAS_SIZE,
            vello_cpu::RenderSettings { level: vello_cpu::Level::new(), num_threads },
        ))
    })
}
