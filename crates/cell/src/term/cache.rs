// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The layout cache: what a shaped line and a whole window keep.

use std::sync::Arc;

use jetfish_engine::Primitive;
use jetfish_text::GlyphRunInfo;

/// A shaped line, cached per `shape_hash`: the glyph runs and the atlas probe
/// output (colors not applied).
#[derive(Debug)]
pub struct LineShape {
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

/// The whole-window layout cache key: width, whole-line scroll, the
/// fractional-row flags, and the visible content hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutKey {
    pub(super) width_bits: u32,
    pub(super) scroll_lines: i64,
    pub(super) content_hash: u64,
}

/// A cached whole-window glyph layout: the key + the resolved glyphs.
pub type LayoutCache = Option<(LayoutKey, Arc<Vec<Primitive>>)>;
