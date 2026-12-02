// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The layout cache.
//!
//! What a shaped line and a whole window keep.

use std::sync::Arc;

use parley::Layout as ParleyLayout;

use jetfish_primitive::Primitive;
use jetfish_text::{ColorBrush, GlyphRunInfo};

/// A shaped line, cached per `shape_hash`.
///
/// The glyph runs and the atlas probe output (colors not applied).
#[derive(Debug)]
pub struct LineShape {
    /// The shape hash (content + cursor + selection) this was shaped for.
    pub(super) hash: u64,
    /// The cached parley layout.
    ///
    /// Reused via `build_into` on re-shape and `break_all_lines` on width
    /// change.
    pub(super) layout: ParleyLayout<ColorBrush>,
    pub(super) runs: Vec<GlyphRunInfo>,
    /// Resolved glyphs (atlas slots + positions, colors not applied).
    pub(super) probe: Vec<Primitive>,
    /// The atlas generation `probe` was resolved against.
    pub(super) atlas_gen: u64,
}

/// A fully-assembled line's glyph quads, cached y-relative (row top = 0).
/// Colors, backgrounds and DECORATIONS are applied; only the row y offset
/// is re-applied on reuse.
#[derive(Debug)]
pub struct LineGlyphs {
    pub(super) glyphs: Vec<Primitive>,
    pub(super) bgs: Vec<Primitive>,
    pub(super) decorations: Vec<Primitive>,
}

/// The whole-window layout cache key.
///
/// Width, whole-line scroll, the fractional-row flags, and the visible
/// content hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutKey {
    pub(super) width_bits: u32,
    pub(super) scroll_lines: i64,
    pub(super) content_hash: u64,
}

/// A cached whole-window glyph layout.
///
/// The key + the resolved glyphs.
pub type LayoutCache = Option<(LayoutKey, Arc<Vec<Primitive>>)>;
