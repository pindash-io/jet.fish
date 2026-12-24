// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-run glyph cursor and iterator.

use std::iter::{Copied, Peekable, Skip, Take, Zip};
use std::slice::Iter;
use std::str::Chars;
use std::vec::IntoIter;

use glam::Vec2;
use jetfish_primitive::GlyphKind;
use jetfish_text::glyph::{GlyphClass, GlyphFill};
use jetfish_text::{ColorBrush, FontInfo, PositionedGlyph};
use parley::{Cluster, Glyph};

/// Returns `true` for a preposed vowel the shaper reorders to the left of its
/// base.
const fn is_reordrant_vowel(c: char) -> bool {
    matches!(
        c,
        '\u{093F}' | '\u{0947}' | '\u{0948}' | '\u{094B}' | '\u{094C}'
            | '\u{0E40}'..='\u{0E44}'
            | '\u{0EC0}'..='\u{0EC4}'
            | '\u{1031}'
    )
}

/// Returns true for a Brahmic (Indic) script char: Devanagari through
/// Sinhala, Thai, Lao, Tibetan, Myanmar, Khmer.
const fn is_indic_script(c: char) -> bool {
    matches!(
        c as u32,
        0x0900..=0x0DFF | 0x0E00..=0x0FFF | 0x1000..=0x109F | 0x1780..=0x17FF
    )
}

/// `(cell_width, char)` per mask glyph, consumed in lock-step.
type MaskPairs<'a> = Peekable<Zip<Copied<Iter<'a, usize>>, Take<Skip<Chars<'a>>>>>;

/// The per-glyph cursors for one run.
///
/// Pen position plus the width/char iterators consumed
/// in lock-step per glyph.
pub(super) struct RunCursor<'a> {
    x: f32,
    /// The current cluster's base cell, the cursor x when the cluster started.
    cluster_base: f32,
    positive_len: usize,
    positive: Peekable<IntoIter<usize>>,
    mask: MaskPairs<'a>,
}

impl<'a> RunCursor<'a> {
    pub(super) fn new(
        x: f32,
        positive: Vec<usize>,
        mask_widths: &'a [usize],
        run_chars: Take<Skip<Chars<'a>>>,
    ) -> Self {
        Self {
            x,
            cluster_base: x,
            positive_len: positive.len(),
            positive: positive.into_iter().peekable(),
            mask: mask_widths.iter().copied().zip(run_chars).peekable(),
        }
    }

    fn positive_width(&mut self) -> Option<usize> {
        self.positive.peek().copied()
    }

    fn advance_positive(&mut self) {
        self.positive.next();
    }

    /// Returns the next mask `(cell_width, char)`. Both `None` past
    /// the run end.
    fn mask(&mut self) -> (Option<usize>, Option<char>) {
        match self.mask.peek() {
            Some(&(w, c)) => (Some(w), Some(c)),
            None => (None, None),
        }
    }

    fn advance_mask(&mut self) {
        self.mask.next();
    }

    fn snap(&mut self, cells: u8, cjk_cell_w: f32) -> f32 {
        let snapped = if cells == 0 { self.cluster_base } else { self.x.round() };
        if cells > 0 {
            self.x += cells as f32 * cjk_cell_w;
        }
        snapped
    }
}

/// The run's positioned glyphs, driven cluster-by-cluster.
pub(super) struct PositionedGlyphs<'a, 'b> {
    /// The remaining grapheme clusters in visual order.
    pub(super) clusters: IntoIter<Cluster<'a, ColorBrush>>,
    /// The current cluster's glyphs, each paired with its pre-consumed width.
    /// The buffer and index, reused across clusters.
    pub(super) pending: Vec<PendingGlyph>,
    pub(super) pending_idx: usize,
    /// Scratch buffers reused across clusters.
    pub(super) scratch_glyphs: Vec<Glyph>,
    pub(super) scratch_masks: Vec<(Option<usize>, Option<char>)>,
    pub(super) cursor: RunCursor<'a>,
    pub(super) text: &'a str,
    /// The shaping font, parsed once for the per-glyph kind.
    pub(super) font_info: &'b FontInfo<'b>,
    pub(super) total_glyphs: usize,
    pub(super) cjk_cell_w: f32,
    pub(super) baseline: f32,
    /// The base glyph's cell-snapped x, for anchoring 0-cell marks over it.
    pub(super) last_snapped_x: &'a mut f32,
    /// The accumulated packed pen.
    pub(super) render_pen: &'a mut f32,
    /// Whether the current cluster is a ligature, fewer glyphs than chars:
    /// its 0-cell marks have their position baked into the glyph.
    pub(super) cluster_ligated: bool,
    /// Whether the current cluster's base char is non-ASCII: its 0-cell
    /// marks are script marks whose position is baked into the glyph.
    pub(super) cluster_non_ascii: bool,
}

/// A glyph plus the width-model entry it consumed, for mask runs.
#[derive(Clone, Copy)]
pub(super) struct PendingGlyph {
    g: Glyph,
    /// The pre-consumed `(width, char)`.
    ///
    /// `None` for color runs, whose positive widths are consumed per
    /// positive-advance glyph.
    mask: Option<(Option<usize>, Option<char>)>,
    /// The glyph's own kind from `font_info`.
    kind: GlyphKind,
    /// The cluster's visual offset from parley.
    visual_x: Option<f32>,
}

impl Iterator for PositionedGlyphs<'_, '_> {
    type Item = PositionedGlyph;

    fn next(&mut self) -> Option<PositionedGlyph> {
        loop {
            if let Some(&p) = self.pending.get(self.pending_idx) {
                self.pending_idx += 1;
                return Some(self.emit_pending(p));
            }
            // Load the next grapheme cluster and stage its glyphs.
            self.refill_pending()?;
        }
    }
}

impl PositionedGlyphs<'_, '_> {
    /// Emits `p` as a positioned glyph, advancing the cursors and pen.
    fn emit_pending(&mut self, p: PendingGlyph) -> PositionedGlyph {
        let g = p.g;
        let grid_advance = vtty_width::cell_advance(g.advance, self.cjk_cell_w);
        let (cells, block_char, kind, mark_char) = if p.kind != GlyphKind::Outline {
            // `1:1` glyph`↔`char: the char's width. A ZWJ family, more glyphs than
            // positive chars, no ligature, degrades to side-by-side members of 1 cell
            // each.
            let cells = if g.advance > 0.0 {
                let c = if self.cursor.positive_len >= self.total_glyphs {
                    self.cursor.positive_width().unwrap_or(1)
                } else {
                    1
                };
                self.cursor.advance_positive();
                c as u8
            } else {
                0
            };
            (cells, 0, GlyphClass::Emoji, None)
        } else {
            let (w, c) = p.mask.expect("mask runs pre-consume a width");
            let cells = mask_cells(w, g.advance, grid_advance, self.cjk_cell_w);
            let block_char = if cells == 1 {
                c.filter(|&c| GlyphFill::new(c).is_some()).map_or(0, |c| c as u32)
            } else {
                0
            };
            // A ligature, mask width None is a packed multi-char
            // cluster, not a cell-aligned wide glyph: Khmer `អា` packs
            // to its 26.6px shaper advance instead of two cells.
            let kind =
                if w.is_none() { GlyphClass::Text } else { GlyphClass::new(cells, block_char, c) };
            (cells, block_char, kind, c)
        };
        // A zero-cell glyph, combining mark anchors at its base's cell
        // start; the builder centers the mark horizontally over that cell.
        let snapped = self.cursor.snap(cells, self.cjk_cell_w);
        // A mark the shaper positioned, a non-zero y offset belongs to
        // its base's cluster, Tibetan vowels, subjoined consonants, `…`:
        // keep the shaper's vertical offset instead of the manual mark
        // lift. A ZWSP-split Latin diacritic has g.y == 0 and still uses
        // `Mark`.
        let kind = match (kind, g.y != 0.0, self.cluster_non_ascii, mark_char) {
            // A preposed/reordrant vowel, `े` `ै` `ो` `ौ`, `เ`, `ເ`, `ေ` is reordered
            // left by the shaper: keep its natural bearing instead of
            // centering it over the base's cell.
            (GlyphClass::Mark, _, _, Some(c)) if is_reordrant_vowel(c) => GlyphClass::ClusterMark,
            (GlyphClass::Mark, true, _, _) => GlyphClass::ShapedMark,
            (GlyphClass::Mark, false, true, _) => GlyphClass::ClusterMark,
            (k, _, _, _) => k,
        };
        // The natural, proportional x for the quad: the accumulated
        // font advances plus the glyph's cluster offset. parley puts a
        // mark at its base's advance, so its ink bearing lands over
        // the base. Box-drawing snaps its pen back to the grid so a
        // cell-aligned glyph (emoji, box) re-aligns the grid; a reordrant
        // vowel keeps its visual offset left of the base.
        let render_x = if kind == GlyphClass::BoxDrawing {
            snapped
        } else if mark_char.is_some_and(is_reordrant_vowel) {
            p.visual_x.unwrap_or(*self.render_pen + g.x)
        } else {
            *self.render_pen + g.x
        };
        // A cell-aligned glyph (emoji, box, fill, icon, mark) advances by its
        // whole cell span so the following text re-aligns; a 1-cell
        // text/powerline glyph keeps its font advance.
        let display_advance = if matches!(kind, GlyphClass::Text | GlyphClass::Powerline) {
            // A text/powerline glyph advances its shaper advance: an Indic-script
            // glyph keeps its packed advance; a monospace or fallback glyph fills
            // the full cell.
            if mark_char.is_some_and(is_indic_script) && (g.advance - self.cjk_cell_w).abs() >= 0.5
            {
                g.advance
            } else {
                self.cjk_cell_w
            }
        } else {
            // A 0-cell sign, a Myanmar vowel, a Khmer coeng keeps its
            // shaper's own advance so its glyphs sit at parley's positions;
            // a cell-owning glyph (emoji, box, fill, icon) advances its cell
            // span.
            if cells == 0 { g.advance } else { cells as f32 * self.cjk_cell_w }
        };
        *self.render_pen += display_advance;
        // A 0-cell mark anchors at its base's cell-snapped origin, the width model's
        // grid, so its cache key stays whole-pixel and stable across the ZWSP-split
        // and fallback cases; a base records its cell-snapped x for the next mark.
        let pos_x = if cells == 0 {
            *self.last_snapped_x
        } else {
            *self.last_snapped_x = snapped;
            snapped
        };
        let cell_col =
            if self.cjk_cell_w > 0.0 { (snapped / self.cjk_cell_w).round() as u32 } else { 0 };
        // A cell-aligned glyph, emoji, box-drawing, fills, icons, marks, is not
        // proportional for the cursor; text/wide/powerline hug the packed ink. A
        // 0-cell spacing sign, Khmer `ោ`, still advances, so it is proportional too.
        let spacing_sign = cells == 0 && g.advance > 0.0;
        let mono = !matches!(kind, GlyphClass::Text | GlyphClass::Wide | GlyphClass::Powerline)
            && !spacing_sign;
        // A fallback-font text/powerline glyph keeps its narrower font
        // advance; a monospace or cell-aligned glyph advances whole cells.
        let proportional = matches!(kind, GlyphClass::Text | GlyphClass::Powerline)
            && (g.advance - self.cjk_cell_w).abs() >= 0.5
            || spacing_sign;
        PositionedGlyph {
            id: g.id,
            pos: Vec2::new(pos_x, self.baseline + g.y),
            render_x,
            cell_col,
            mono,
            proportional,
            packed_end: render_x + display_advance,
            cells,
            kind,
            block_char,
        }
    }

    /// Loads the next non-continuation cluster and stages its glyphs as
    /// pending, skipping ligature continuations that own no glyphs.
    fn refill_pending(&mut self) -> Option<()> {
        loop {
            let cluster = self.clusters.next()?;
            if cluster.is_ligature_continuation() {
                // The mask cursor now spans every char, color and outline alike, so a ligature
                // continuation always consumes its char slot.
                self.cursor.advance_mask();
                continue;
            }
            self.scratch_glyphs.clear();
            self.scratch_glyphs.extend(cluster.glyphs());
            self.cursor.cluster_base = self.cursor.x.round();
            self.cluster_non_ascii =
                self.text[cluster.text_range()].chars().next().is_some_and(|c| !c.is_ascii());
            // A reordrant vowel occupies its own cluster but the shaper,
            // reorder/pref places it visually left of the base cluster;
            // its logical pen position is after the base, so capture the
            // visual offset here for emit_pending to use.
            let reordrant =
                self.text[cluster.text_range()].chars().next().is_some_and(is_reordrant_vowel);
            let visual_x = if reordrant { cluster.visual_offset() } else { None };
            // The cluster's kind from its first glyph, never the run lead, so a mixed-kind
            // run, bitmap flag beside an outline regional indicator, picks its
            // mask/positive cursor per glyph.
            let cluster_kind = self
                .scratch_glyphs
                .first()
                .map(|g| self.font_info.glyph_info(g.id).0)
                .unwrap_or(GlyphKind::Outline);
            let char_count = self.text[cluster.text_range()].chars().count();
            self.pending.clear();
            if cluster_kind == GlyphKind::Outline {
                // One width-model entry per char, kept so a non-ligated cluster pairs each
                // glyph with its own char, a Khmer spacing vowel like `ោ` stays one cell.
                self.scratch_masks.clear();
                self.scratch_masks.extend((0..char_count).map(|_| {
                    let m = self.cursor.mask();
                    self.cursor.advance_mask();
                    m
                }));
                // A ligature, one glyph for several chars, e.g. Thai `ท`+`ำ` spans the glyph's
                // own advance: parley already packed the sub-cluster, Khmer subscripts take no
                // cell, the Thai `ทำ` ligature spans two, so the write-time width sum would
                // over-count.
                let ligated = self.scratch_glyphs.len() < char_count;
                self.cluster_ligated = ligated;
                // A ligature, one glyph for several chars spans the glyph's
                // own packed advance, but never more cells than the write-time
                // width model consumed: a 0-cell spacing vowel folds into its
                // base, and a coeng subscript still packs to one cell.
                let width_sum =
                    self.scratch_masks.iter().map(|&(w, _)| w.unwrap_or(0)).sum::<usize>();
                self.pending.extend(self.scratch_glyphs.iter().copied().enumerate().map(
                    |(i, g)| PendingGlyph {
                        g,
                        mask: if ligated {
                            if i == 0 {
                                let grid_advance =
                                    vtty_width::cell_advance(g.advance, self.cjk_cell_w);
                                let cells = width_sum.min(mask_cells(
                                    None,
                                    g.advance,
                                    grid_advance,
                                    self.cjk_cell_w,
                                )
                                    as usize);
                                self.scratch_masks.first().map(|&(_, c)| (Some(cells), c))
                            } else {
                                Some((Some(0), None))
                            }
                        } else {
                            // More glyphs than chars, a lone coeng over a space, degrade to side-by-side
                            // members.
                            Some(
                                self.scratch_masks
                                    .get(i)
                                    .copied()
                                    .unwrap_or((Some(if g.advance > 0.0 { 1 } else { 0 }), None)),
                            )
                        },
                        kind: GlyphKind::Outline,
                        visual_x,
                    },
                ));
            } else {
                // Skip the color cluster's chars in the mask cursor so a
                // following outline glyph stays aligned.
                for _ in 0..char_count {
                    self.cursor.advance_mask();
                }
                self.pending.extend(self.scratch_glyphs.iter().copied().map(|g| PendingGlyph {
                    g,
                    mask: None,
                    kind: cluster_kind,
                    visual_x: None,
                }));
            }
            self.pending_idx = 0;
            return Some(());
        }
    }
}

/// Returns the mask glyph's cell count.
const fn mask_cells(w: Option<usize>, raw_advance: f32, grid_advance: f32, cjk_cell_w: f32) -> u8 {
    match w {
        Some(0) => 0,
        Some(n) => n as u8,
        None => {
            if raw_advance < cjk_cell_w * 0.5 {
                0
            } else {
                (grid_advance / cjk_cell_w).round() as u8
            }
        }
    }
}
