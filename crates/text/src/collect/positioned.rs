// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! One glyph's placement, and the iterator that positions a run's glyphs.

use std::iter::{Copied, Peekable, Skip, Take};
use std::slice::Iter;
use std::str::Chars;
use std::vec::IntoIter;

use glam::Vec2;
use parley::Glyph;

use crate::glyph::fill::GlyphFill;
use crate::glyph::kind::GlyphKind;

type PositiveWidths = Peekable<IntoIter<usize>>;
type MaskWidths<'a> = Peekable<Copied<Iter<'a, usize>>>;
type RunChars<'a> = Peekable<Take<Skip<Chars<'a>>>>;

/// A positioned glyph: id, snapped origin, cell width, rendering kind, and
/// the fill codepoint (non-zero only for a fill glyph).
#[derive(Clone, Copy, Debug)]
pub struct PositionedGlyph {
    /// The glyph id.
    pub id: u32,
    /// The snapped origin (logical px).
    pub pos: Vec2,
    /// The cell width (0 for a combining mark over its base).
    pub cells: u8,
    pub(crate) kind: GlyphKind,
    pub(crate) block_char: u32,
}

/// The per-glyph cursors for one run: the pen position plus the width/char
/// iterators consumed in lock-step per glyph.
pub(super) struct RunCursor<'a> {
    x: f32,
    positive_len: usize,
    positive: PositiveWidths,
    mask_widths: MaskWidths<'a>,
    run_chars: RunChars<'a>,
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
            positive_len: positive.len(),
            positive: positive.into_iter().peekable(),
            mask_widths: mask_widths.iter().copied().peekable(),
            run_chars: run_chars.peekable(),
        }
    }

    fn positive_width(&mut self) -> Option<usize> {
        self.positive.peek().copied()
    }

    fn advance_positive(&mut self) {
        self.positive.next();
    }

    fn mask_width(&mut self) -> Option<usize> {
        self.mask_widths.peek().copied()
    }

    fn advance_mask_width(&mut self) {
        self.mask_widths.next();
    }

    fn mask_char(&mut self) -> Option<char> {
        self.run_chars.peek().copied()
    }

    fn advance_mask_char(&mut self) {
        self.run_chars.next();
    }

    fn snap(
        &mut self,
        cells: u8,
        cjk_cell_w: f32,
        last_snapped: &mut f32,
    ) -> f32 {
        let snapped = if cells == 0 { *last_snapped } else { self.x.round() };
        if cells > 0 {
            self.x += cells as f32 * cjk_cell_w;
            *last_snapped = snapped;
        }
        snapped
    }
}

/// The lazy iterator over a run's positioned glyphs, driven by the per-glyph
/// cursor. Mirrors parley's `Glyphs`: the `next()` state machine advances the
/// width/char cursors in lock-step.
pub(super) struct PositionedGlyphs<'a, I: Iterator<Item = Glyph>> {
    pub(super) glyphs: I,
    pub(super) cursor: RunCursor<'a>,
    pub(super) is_color: bool,
    pub(super) is_bitmap: bool,
    pub(super) total_glyphs: usize,
    pub(super) cjk_cell_w: f32,
    pub(super) baseline: f32,
    pub(super) last_snapped: &'a mut f32,
}

impl<I: Iterator<Item = Glyph>> Iterator for PositionedGlyphs<'_, I> {
    type Item = PositionedGlyph;

    fn next(&mut self) -> Option<PositionedGlyph> {
        let g = self.glyphs.next()?;
        let grid_advance =
            vtty_width::cell_advance(g.advance, self.cjk_cell_w);
        let (cells, block_char, kind) = if self.is_color || self.is_bitmap {
            // 1:1 glyph↔char: the char's width. A ZWJ family (more glyphs
            // than positive chars, no ligature) degrades to side-by-side
            // members of 1 cell each.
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
            (cells, 0, GlyphKind::Emoji)
        } else {
            // A combining mark's advance is ~0, so a glyph far below a cell is a
            // 0-cell mark attaching to the previous base, never a spacing glyph. A
            // full-cell advance whose char is width 0 in the model is 0-cell too.
            let w = self.cursor.mask_width();
            self.cursor.advance_mask_width();
            let c = self.cursor.mask_char();
            let cells =
                mask_cells(w, g.advance, grid_advance, self.cjk_cell_w);
            // The fill-glyph codepoint (0 unless this is a fill glyph) so the
            // renderer can draw the solid rects as whole-pixel fills.
            let block_char = if cells == 1 {
                c.filter(|&c| GlyphFill::new(c).is_some())
                    .map_or(0, |c| c as u32)
            } else {
                0
            };
            self.cursor.advance_mask_char();
            (cells, block_char, GlyphKind::new(cells, block_char, c))
        };
        // A zero-cell glyph (combining mark) anchors at its base's cell start;
        // the builder centers the mark horizontally over that cell.
        let snapped =
            self.cursor.snap(cells, self.cjk_cell_w, self.last_snapped);
        Some(PositionedGlyph {
            id: g.id,
            pos: Vec2::new(snapped, self.baseline + g.y),
            cells,
            kind,
            block_char,
        })
    }
}

/// A mask glyph's cell count from the width model. The write-time width is
/// the truth: an attached mark is 0 cells, a lone mark 1, a glyph 1 or 2. The
/// font's zero advance must not demote a lone mark to 0 cells (the next glyph
/// would overlap it).
const fn mask_cells(
    w: Option<usize>,
    raw_advance: f32,
    grid_advance: f32,
    cjk_cell_w: f32,
) -> u8 {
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
