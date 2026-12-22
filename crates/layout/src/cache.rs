// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Layout cache.
//!
//! What a shaped line and a whole window keep.

use std::sync::Arc;

use jetfish_primitive::Primitive;
use jetfish_text::{ColorBrush, GlyphRunInfo};
use parley::Layout as ParleyLayout;

/// A shaped line, cached per `shape_hash`.
///
/// Glyph runs and the atlas probe output, colors not applied.
#[derive(Debug)]
pub struct LineShape {
    /// The shape hash, content + cursor + selection this was shaped for.
    pub hash: u64,
    /// The cached parley layout.
    ///
    /// Reused via `build_into` on re-shape and `break_all_lines`
    /// on width change.
    pub layout: ParleyLayout<ColorBrush>,
    /// The collected cell-aware glyph runs.
    pub runs: Vec<GlyphRunInfo>,
    /// The resolved glyphs, atlas slots + positions, colors not applied.
    pub probe: Vec<Primitive>,
    /// The atlas generation `probe` was resolved against.
    pub atlas_gen: u64,
}

/// The fully-assembled line's glyph quads, cached at their row y offset.
#[derive(Debug)]
pub struct LineGlyphs {
    /// The foreground glyph quads.
    pub glyphs: Vec<Primitive>,
    /// The background quads.
    pub bgs: Vec<Primitive>,
    /// The underline/strikethrough decoration quads.
    pub decorations: Vec<Primitive>,
    /// The row y offset the quads are positioned at.
    pub y: f32,
}

/// The whole-window layout cache key.
///
/// Width, whole-line scroll, and the visible content hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutKey {
    /// The viewport width bits.
    pub width_bits: u32,
    /// The whole-line scroll offset.
    pub scroll_lines: i64,
    /// The visible content hash.
    pub content_hash: u64,
}

/// The cached whole-window glyph layout.
///
/// Key + the resolved glyphs.
pub type LayoutCache = Option<(LayoutKey, Arc<Vec<Primitive>>)>;
