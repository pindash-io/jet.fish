// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rendering facet.
//!
//! Glyph layout, rasterization state, cell metrics, blink.

use alloc::sync::Arc;
use alloc::vec::Vec;

use glam::Vec2;
use jetfish_primitive::Primitive;
use jetfish_protocol::Result;
use vello_cpu::Pixmap;

use crate::ImageQuad;
use crate::engine::selection::SelectionState;

/// A resolved glyph batch.
///
/// Positioned primitives plus the pixmaps they reference.
#[derive(Clone, Debug)]
pub struct GlyphBatch {
    /// The positioned draw primitives, glyphs, backgrounds, and decorations.
    pub glyphs: Arc<Vec<Primitive>>,
    /// The atlas pixmaps the glyphs reference.
    pub pixmaps: Vec<Arc<Pixmap>>,
}

impl GlyphBatch {
    /// Constructs a batch from positioned glyphs and their atlas pixmaps.
    #[must_use]
    pub const fn new(glyphs: Arc<Vec<Primitive>>, pixmaps: Vec<Arc<Pixmap>>) -> Self {
        Self { glyphs, pixmaps }
    }
}

/// A facet that lays out a frame's glyphs.
///
/// Reports the atlas, cell and blink state around them.
pub trait Rendering {
    /// Lays out and rasterizes the visible glyphs.
    fn layout(&mut self, width: f32, viewport_top: f32, viewport_bottom: f32)
    -> Result<GlyphBatch>;

    /// Sets the selection so the layout breaks ligatures at its edges.
    fn set_selection(&mut self, _selection: SelectionState) {}

    /// Underlines `uri` while the Option key is held.  `None` clears it. Returns
    /// `true` when the hovered link changed, queue a redraw.
    fn set_hover_link(&mut self, _uri: Option<&str>, _abs_line: usize, _col: usize) -> bool {
        false
    }

    /// Returns the images to render this frame, or `None` when empty.
    fn images(&self) -> Option<Vec<ImageQuad>> {
        None
    }

    /// Sets the base font size. Invalidates the layout.
    fn set_font_size(&mut self, size: f32);

    /// Sets the physical-to-logical pixel scale.
    ///
    /// The window scale factor. Invalidates the layout.
    fn set_scale_factor(&mut self, _scale: f32) {}

    /// Returns the base font size in logical pixels.
    fn font_size(&self) -> f32;

    /// Bumps when glyphs rasterize into the atlas.
    fn atlas_generation(&self) -> u64 {
        0
    }

    /// Returns one cell in physical pixels.
    fn cell_size(&self) -> Vec2 {
        Vec2::ZERO
    }

    /// Returns the viewport rows.
    fn rows(&self) -> usize {
        0
    }

    /// Returns `true` if the last layout enqueued missing glyphs.
    fn pending_raster(&self) -> bool {
        false
    }

    /// Returns `true` if layout returns viewport-relative glyphs.
    fn viewport_cropped(&self) -> bool {
        false
    }

    /// Flips the text-blink phase.
    ///
    /// Returns `true` to redraw.
    fn toggle_blink(&mut self) -> bool {
        false
    }

    /// Marks the cursor-blink layout dirty after the host flipped the shared
    /// phase.
    ///
    /// Returns `true` to redraw.
    fn toggle_cursor_blink(&mut self) -> bool {
        false
    }

    /// Returns `true` if any span blinks.
    fn has_blink(&self) -> bool {
        false
    }

    /// Returns `true` if the cursor blinks.
    fn cursor_blink(&self) -> bool {
        false
    }
}
