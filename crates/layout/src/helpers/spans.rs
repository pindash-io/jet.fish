// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The cell-spans builder, text and style runs for one line.

use super::*;

/// Reused across `emit_line` calls; buffers are cleared, not reallocated.
#[derive(Debug, Default)]
pub struct CellSpansBuilder {
    text: String,
    spans: Spans,
    cursor_range: Option<Range<usize>>,
    cursor_col: Option<usize>,
    selected_cols: Option<Range<usize>>,
    shaping_splits: Vec<usize>,
    col: usize,
    last_style: Option<Style>,
    last_inverse: Option<bool>,
    last_selected: Option<bool>,
    last_cell_char: Option<char>,
    last_cell_coeng: bool,
}

impl CellSpansBuilder {
    /// Resets for a new line.
    pub fn begin(&mut self, cursor_col: Option<usize>, selected_cols: Option<Range<usize>>) {
        self.text.clear();
        self.spans.clear();
        self.cursor_range = None;
        self.cursor_col = cursor_col;
        self.selected_cols = selected_cols;
        self.shaping_splits.clear();
        self.col = 0;
        self.last_style = None;
        self.last_inverse = None;
        self.last_selected = None;
        self.last_cell_char = None;
        self.last_cell_coeng = false;
    }

    /// Appends one materialized cell and its combining mark to the text and spans,
    /// splitting the span when the style, inverse or selection changes.
    pub fn push_cell(&mut self, cell: &Cell, styles: &StyleSet, combining: Option<&str>) {
        let cell_w = cell.width().max(1) as usize;
        let start = self.text.len();
        let selected =
            self.selected_cols.is_some_and(|r| self.col < r.end && r.start < self.col + cell_w);
        // Record a shaping split when a selection edge separates two chars that form a
        // multi-cell ligature, `..`, `=>`, `->`, `==`, `||`, `…`. Single-glyph
        // contextual alternates, a time `:` centered between digits, must not split,
        // or the glyph changes font/baseline.
        if let (Some(prev_selected), Some(prev_char)) = (self.last_selected, self.last_cell_char)
            && prev_selected != selected
            && ligature_pair(prev_char, cell.ch())
        {
            self.shaping_splits.push(start);
        }
        self.last_selected = Some(selected);
        // A 0-width cell is a lone mark, `SGR` split a combining mark into its own
        // cell: give it a ZWSP so parley shapes it at its own cell, not merged into
        // the previous grapheme, the accent on the space.
        if cell.width() == 0 {
            self.text.push('\u{200B}');
        }
        // Between two non-ASCII cells, separate the graphemes so parley cannot
        // merge them into a bogus multi-cell cluster, Thai `ห` + `ฉ`. A spacing
        // mark, Thai `ำ` still joins its base via GB9a, and a Lao/Thai postposed
        // vowel, `າ`, `า` or a Lao preposed vowel, `ເ` belongs to the same visual
        // syllable, so those are not split either.
        if let Some(prev) = self.last_cell_char
            && !prev.is_ascii()
            && !cell.ch().is_ascii()
            && !self.last_cell_coeng
            && !joins_following_base(prev)
            && !joins_preceding_base(cell.ch())
            && vtty_width::Properties::get(cell.ch()).gcb() == vtty_width::Gcb::Other
        {
            self.text.push('\u{200B}');
        }
        // A skin-tone modifier attaches only to an Emoji_Modifier_Base; after
        // any other char it is a standalone 2-cell swatch, so split it from
        // the grapheme, otherwise GB9 merges `x🏻` into one cluster.
        if let Some(prev) = self.last_cell_char
            && vtty_width::Properties::get(cell.ch()).is_emoji_modifier()
            && !vtty_width::Properties::get(prev).is_modifier_base()
        {
            self.text.push('\u{200B}');
        }
        self.last_cell_char = Some(cell.ch());
        // The cursor cell's range is the char itself, not the ZWSP separator
        // pushed before it.
        let char_start = self.text.len();
        // Blank cells are ordinary spaces: width-1 and printable.
        self.text.push(cell.ch());
        if let Some(cm) = combining {
            // ZWSP splits the base`↔`mark grapheme so parley doesn't precompose,
            // e + U+0301: `é`. Only split a canonically-composing pair;
            // VS16/VS15/ZWJ stay with the emoji cluster.
            if cell.ch() != ' '
                && cm.chars().next().is_some_and(|m| vtty_width::has_precomposed(cell.ch(), m))
            {
                self.text.push('\u{200B}');
            }
            self.text.push_str(cm);
        }
        self.last_cell_coeng = combining.is_some_and(|cm| cm.chars().any(joins_following_base));
        let end = self.text.len();
        if let Some(cc) = self.cursor_col
            && self.col <= cc
            && cc < self.col + cell_w
            && char_start != end
        {
            self.cursor_range = Some(Range { start: char_start, end });
        }
        self.col += cell_w;
        if start == end {
            return; // zero-width spacer cell
        }
        let attrs = cell.attrs(styles);
        let style = attrs.to_span_style();
        // `SGR 7` inverse is resolved at RGB level and not carried in the span
        // style, but it must still split the span. Selection edges do not
        // split spans here: they are handled by `shaping_splits` above.
        let inverse = attrs.inverse();
        if self.last_style == Some(style) && self.last_inverse == Some(inverse) {
            if let Some(sp) = self.spans.last_mut() {
                sp.range.end = end;
            }
        } else {
            self.spans.push(Span::new(Range { start, end }, style));
        }
        self.last_style = Some(style);
        self.last_inverse = Some(inverse);
    }

    /// Returns the built text + spans + cursor range, borrowed from the scratch
    /// buffers.
    #[must_use]
    pub fn finish(&self) -> (&str, &Spans, Option<Range<usize>>) {
        // Expand the cursor range to the whole grapheme cluster so the
        // isolation does not split a SpacingMark from its base, Thai `ทำ`'s `ำ`.
        // Never shrink: a ZWJ family's cell already spans its whole cluster.
        let cursor_range = self.cursor_range.map(|r| {
            let start = grapheme_start(&self.text, r.start);
            let end = r.end.max(grapheme_end(&self.text, r.start));
            Range { start, end }
        });
        (&self.text, &self.spans, cursor_range)
    }

    /// Returns the same-char selection-edge byte offsets that
    /// need a shaping split.
    #[must_use]
    pub fn shaping_splits(&self) -> &[usize] {
        &self.shaping_splits
    }
}
