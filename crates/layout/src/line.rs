// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A single terminal line with its own cached parley layout.

use parley::Layout;

use jetfish_text::ColorBrush;
use jetfish_text::Primitive;

/// Soft-wrap cell background: `(fragment, col, packed rgb8, cell_width)`.
pub type CellBg = (usize, usize, u32, u8);

/// A single terminal line with its own cached parley layout.
pub struct Line {
    /// Line text without the trailing newline. Used to detect changes: when
    /// the current text differs from this, the cached layout is stale.
    pub text: String,
    /// The text actually fed to parley (visible cells only: differs from
    /// `text` for cell-grid lines with wide chars, whose continuation cell
    /// is skipped). Used to map glyphs back to chars for width snapping.
    pub layout_text: String,
    /// Byte offset of this line's start in `state.text` (for SGR span lookup),
    /// or `usize::MAX` when the line is entirely archived.
    pub state_byte: usize,
    /// Hash of the SGR spans over this line: detects color/style-only
    /// changes (same text, different SGR), which `text_changed` misses.
    pub spans_hash: u64,
    /// Cached parley layout. `None` until the caller builds it.
    pub layout: Option<Layout<ColorBrush>>,
    /// Cached line-local GPU glyphs (built once from `layout`).
    pub glyphs: Option<Vec<Primitive>>,
    /// True when the last probe enqueued missing glyphs: limits the
    /// post-drain re-probe to lines that actually missed.
    pub glyphs_missing: bool,
    /// Soft-wrap fragments' per-cell backgrounds, cached so the renderer
    /// skips the scan every frame. `None` when unused.
    pub cell_bgs: Option<Vec<CellBg>>,
}

impl Line {
    /// A fresh line with the given text and state-byte mapping.
    #[must_use]
    #[inline]
    pub const fn new(text: String, state_byte: usize) -> Self {
        Self {
            text,
            layout_text: String::new(),
            state_byte,
            spans_hash: 0,
            layout: None,
            glyphs: None,
            glyphs_missing: false,
            cell_bgs: None,
        }
    }

    /// The visual height (rows × `cell_h`), falling back to `cell_h` before a
    /// layout exists. Count rows: parley's per-line height can exceed
    /// `cell_h` and would shift the box border off the pixel grid.
    #[must_use]
    pub fn visual_height(&self, cell_h: f32) -> f32 {
        self.layout
            .as_ref()
            .map_or(cell_h, |l| l.lines().count() as f32 * cell_h)
    }
}
