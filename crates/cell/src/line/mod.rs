// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell storage: materialized cells and the clustered/grid line shapes.

use std::sync::Arc;

use compact_str::CompactString;

use jetfish_command::Hyperlink;
use jetfish_protocol::Attrs;
use jetfish_protocol::new_hasher;

mod cell;
mod cell_extra;
mod clustered;
mod materialized;
mod ops;
mod style_set;

pub use cell::Cell;
pub use cell_extra::CellExtra;
pub use clustered::ClusteredLine;
pub(crate) use materialized::GlyphSpec;
pub use materialized::Materialized;
pub(crate) use ops::{
    blank_cell, clear_wide_cells, collect_combining, erase_full, is_selector,
    is_vs_selector, is_wide_lead, is_wide_trailer, prefix_fitting,
    prefix_fitting_from_widths, visible_cells_from_text,
};
use ops::{cont_lead, is_mark_base};
pub use style_set::StyleSet;

/// A terminal row: clustered text (append-optimized) or a materialized cell
/// grid (random access).
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// Append-optimized contiguous text storage.
    Clustered(ClusteredLine),
    /// Random-access cell grid + its rare extras (combining marks/hyperlinks).
    Cells(Materialized),
}

/// What a mark attachment did; the append and mid-line paths map it
/// differently.
pub(crate) enum MarkAttach {
    /// The mark appended to the base without adding a cell.
    Appended,
    /// The `space + mark + mark` promotion added a standalone cell.
    Promoted,
}

/// How a mid-line mark candidate resolved its base.
pub(crate) enum LeadResolve {
    /// The base cell index.
    Lead(usize),
    /// Skip to the next candidate.
    Skip,
    /// No base: drop the mark.
    Drop,
}
/// One cell write: column, char, width, and the SGR, hyperlink and protection
/// context.
pub(crate) struct CellWrite {
    pub(crate) x: usize,
    pub(crate) ch: char,
    pub(crate) combining: Option<Arc<CompactString>>,
    pub(crate) width: u8,
    pub(crate) attrs: Attrs,
    pub(crate) hyperlink: Option<Arc<Hyperlink>>,
    pub(crate) protected: bool,
    pub(crate) prefer_before: bool,
}

impl Line {
    pub(crate) const fn new() -> Self {
        Self::Clustered(ClusteredLine::new())
    }

    pub(crate) const fn cells(cells: Vec<Cell>) -> Self {
        Self::Cells(Materialized::new(cells))
    }

    /// A full-width blank line in the clustered shape: one gap cluster carrying
    /// the erase style.
    pub(crate) fn blank_with_style(style: u16, width: usize) -> Self {
        Self::Clustered(ClusteredLine::blank(width, style))
    }

    /// Whether this line is already the full-width blank for `style`.
    #[inline]
    pub(crate) fn is_blank(&self, style: u16, width: usize) -> bool {
        match self {
            Self::Clustered(line) => line.is_blank(style, width),
            Self::Cells(_) => false,
        }
    }

    /// Reset to a full-width blank in place, reusing the allocation; a cell-grid
    /// row fills its buffer instead.
    pub(crate) fn reset_to_blank(&mut self, style: u16, width: usize) {
        match self {
            Self::Clustered(line) => line.reset_to_blank(style, width),
            // Filling 80 cells in place costs more than the clustered blank's
            // fast exit on the next erase.
            Self::Cells(_) => *self = Self::blank_with_style(style, width),
        }
    }

    /// Rebuild a cell-grid line from visible cells, re-adding the wide trailers.
    pub(crate) fn from_visible_cells(visible: Materialized) -> Self {
        Self::cells(visible.with_wide_trailers().cells)
    }

    /// Rebuild a clustered line from visible cells (the reflow path);
    /// DECSCA-protected cells fall back to the grid, which has the per-cell bit.
    pub(crate) fn from_visible_cells_clustered(
        visible: &Materialized,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
    ) -> Self {
        if visible.iter().any(|c| c.protected()) {
            return Self::from_visible_cells(visible.clone());
        }
        Self::cluster_visible(visible, arena, offset, styles)
    }

    /// Cluster runs of equal attrs and hyperlink, dropping the per-cell
    /// `protected` bit.
    fn cluster_visible(
        visible: &Materialized,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
    ) -> Self {
        let mut line = Self::new();
        let mut i = 0;
        while i < visible.len() {
            let attrs = visible[i].attrs(styles);
            let hyperlink = visible.hyperlink_arc(i);
            let mut text = String::new();
            let mut width = 0_u16;
            while i < visible.len()
                && visible[i].attrs(styles) == attrs
                && visible.hyperlink_arc(i) == hyperlink
            {
                let c = &visible[i];
                text.push(c.ch());
                if let Some(cm) = visible.combining(i) {
                    text.push_str(cm);
                }
                width += c.width() as u16;
                i += 1;
            }
            line.append_run(
                arena, offset, styles, &text, width, attrs, hyperlink, false,
                false, None, true,
            );
        }
        line
    }

    /// Compact a materialized line into the clustered shape once it leaves the
    /// viewport, which never needs the per-cell `protected` bit.
    pub(crate) fn recluster(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
    ) {
        if let Self::Cells(_) = self {
            let visible = self.visible_cells(arena, offset);
            let mut compact =
                Self::cluster_visible(&visible, arena, offset, styles);
            compact.set_wrapped(self.wrapped());
            *self = compact;
        }
    }

    /// Freeze the storage slack once the line leaves the cursor row.
    pub(crate) const fn freeze(&mut self) {
        if let Self::Clustered(line) = self {
            line.freeze();
        }
    }

    /// Whether the cluster vec spilled to the heap, the only state `freeze`
    /// reclaims.
    #[inline]
    pub(crate) const fn clusters_spilled(&self) -> bool {
        match self {
            Self::Clustered(line) => line.clusters_spilled(),
            Self::Cells(_) => false,
        }
    }

    /// linewrapped: this row's content continues onto the next row.
    pub const fn wrapped(&self) -> bool {
        match self {
            Self::Clustered(cl) => cl.wrapped,
            Self::Cells(cells) => cells.wrapped,
        }
    }

    pub(crate) const fn set_wrapped(&mut self, wrapped: bool) {
        match self {
            Self::Clustered(cl) => cl.wrapped = wrapped,
            Self::Cells(cells) => cells.wrapped = wrapped,
        }
    }

    /// Length in cells.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Clustered(cl) => cl.len as usize,
            Self::Cells(cells) => cells.len(),
        }
    }

    /// Drop trailing gap clusters so `len()` is the content end.
    pub(crate) fn truncate_trailing_blanks(&mut self) {
        if let Self::Clustered(cl) = self {
            cl.truncate_trailing_blanks();
        }
    }

    /// Whether an ASCII append can skip the trailing-blank and ZWJ prep; the grid
    /// shape always says no.
    #[inline]
    pub(crate) fn tail_clean_for_ascii(&self) -> bool {
        match self {
            Self::Clustered(cl) => cl.tail_clean_for_ascii(),
            Self::Cells(_) => false,
        }
    }

    /// Whether the line is the materialized grid (a mid-line write coerced it),
    /// the only shape `recluster` needs.
    #[inline]
    pub(crate) const fn is_cells(&self) -> bool {
        matches!(self, Self::Cells(_))
    }

    /// Whether the line has zero cells.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the last non-blank cluster ends in an open ZWJ, the state the
    /// append path merges a target into.
    pub(crate) fn ends_with_zwj(&self, arena: &[u8], offset: usize) -> bool {
        match self {
            Self::Clustered(cl) => cl.trailing_zwj(arena, offset),
            Self::Cells(cells) => {
                let mut idx = cells.len();
                while idx > 0 {
                    idx -= 1;
                    let cell = &cells[idx];
                    // A wide glyph's continuation carries no combining: walk back to
                    // the glyph. A blank is always width 1, so no width check is
                    // needed.
                    if cell.ch() == ' ' && idx > 0 {
                        continue;
                    }
                    return cells.combining_ends_zwj(idx);
                }
                false
            }
        }
    }

    /// Whether the glyph before `x` ends in an open ZWJ; the tail is the wrong
    /// answer after an IRM shift.
    pub(crate) fn ends_with_zwj_at(
        &self,
        arena: &[u8],
        offset: usize,
        x: usize,
    ) -> bool {
        match self {
            Self::Clustered(cl) => {
                // Clustered lines only grow by append, so the cursor is at
                // the line end: same as trailing_zwj().
                cl.trailing_zwj(arena, offset)
            }
            Self::Cells(cells) => {
                let idx =
                    x.saturating_sub(1).min(cells.len().saturating_sub(1));
                // Walk back over a wide glyph's blank continuation cell.
                let idx = cont_lead(cells, idx);
                cells.combining_ends_zwj(idx)
            }
        }
    }

    /// A cheap hash of the text and attributes (hyperlinks elided) for
    /// viewport-diff caching.
    #[must_use]
    pub fn content_hash(
        &self,
        arena: &[u8],
        offset: usize,
        styles: &[Attrs],
    ) -> u64 {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent(
            "content_hash",
        );
        use core::hash::{Hash, Hasher};
        let mut h = new_hasher();
        match self {
            Self::Clustered(cl) => {
                cl.as_str(arena, offset).hash(&mut h);
                // The leading gap is content (it shifts every cell's column),
                // so it must invalidate the layout cache too.
                cl.start_col.hash(&mut h);
                for c in &cl.clusters {
                    c.cell_width.hash(&mut h);
                    styles[c.style as usize].hash(&mut h);
                    // `blank` matters: a gap vs an equal-width space run
                    // reconstructs differently (space vs text).
                    c.blank.hash(&mut h);
                    // A hyperlink is a rendering input (underline + hover),
                    // so it must invalidate the viewport layout cache too.
                    if let Some(link) = c.hyperlink(&cl.extras) {
                        link.uri.hash(&mut h);
                    }
                }
            }
            Self::Cells(cells) => {
                for c in cells {
                    c.ch().hash(&mut h);
                    c.attrs(styles).hash(&mut h);
                    c.width().hash(&mut h);
                    c.protected().hash(&mut h);
                    // Marks and hyperlinks live in `extra`, not `ch`: without them
                    // a VS16 or OSC 8 change would serve a stale layout.
                    if let Some(extra) = &c.extra_ref(cells.extras_slice()) {
                        extra.combining().hash(&mut h);
                        extra.hyperlink().hash(&mut h);
                    }
                }
            }
        }
        h.finish()
    }

    /// Diagnostic: report a clustered line whose range is not on UTF-8 char
    /// boundaries.
    #[doc(hidden)]
    pub fn probe_as_str(
        &self,
        arena: &[u8],
        offset: usize,
    ) -> Result<(), String> {
        if let Self::Clustered(cl) = self {
            let start = offset + cl.range.start;
            let end = offset + cl.range.end;
            let text = std::str::from_utf8(arena)
                .map_err(|_| "arena is not valid UTF-8".to_string())?;
            if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                return Err(format!(
                    "range {:?} offset {offset} arena {:?} (start={start} end={end})",
                    cl.range, arena
                ));
            }
        }
        Ok(())
    }

    /// The archive text, trailing blanks trimmed: borrowed for a clustered line
    /// without a gap, owned otherwise.
    pub(crate) fn trimmed_str<'a>(
        &self,
        arena: &'a [u8],
        offset: usize,
    ) -> std::borrow::Cow<'a, str> {
        match self {
            Self::Clustered(cl) => {
                let text = cl.as_str(arena, offset).trim_end();
                if text.is_empty() || cl.start_col == 0 {
                    std::borrow::Cow::Borrowed(text)
                } else {
                    // The leading gap is the raw-LF column pad: emit it as spaces so
                    // the archived line keeps its column, as `text()` does.
                    let mut s = String::with_capacity(
                        cl.start_col as usize + text.len(),
                    );
                    for _ in 0..cl.start_col {
                        s.push(' ');
                    }
                    s.push_str(text);
                    std::borrow::Cow::Owned(s)
                }
            }
            Self::Cells(_) => std::borrow::Cow::Owned(
                self.text(arena, offset).trim_end().to_owned(),
            ),
        }
    }

    /// The line's text with gap clusters as spaces, as copy and conformance see
    /// it.
    #[must_use]
    pub fn text(&self, arena: &[u8], offset: usize) -> String {
        // `visible_cells` is the one materialization path: it skips wide
        // continuations and yields lead cells with their extras; `text` flattens
        // that view.
        let m = self.visible_cells(arena, offset);
        let mut s = String::with_capacity(self.len());
        for (i, cell) in m.cells.iter().enumerate() {
            s.push(cell.ch());
            if let Some(cm) = m.combining(i) {
                s.push_str(cm);
            }
        }
        s
    }

    /// The visible cells: wide chars once with `width == 2`, gaps expanded to
    /// blanks.
    #[must_use]
    pub fn visible_cells(&self, arena: &[u8], offset: usize) -> Materialized {
        match self {
            Self::Clustered(cl) => cl.visible_cells(arena, offset),
            Self::Cells(m) => {
                // Skip wide continuation cells (stored as separate width-0 cells);
                // the extras table is shared by `extra_idx` and stays whole.
                let mut cells = Vec::with_capacity(m.cells.len());
                let mut skip = 0_usize;
                for cell in &m.cells {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    cells.push(*cell);
                    if cell.width() > 1 {
                        skip = cell.width() as usize - 1;
                    }
                }
                Materialized {
                    cells,
                    extras: m.extras.clone(),
                    wrapped: false,
                    dead_len: 0,
                    blank: false,
                }
            }
        }
    }

    /// The rendered width of the cell at `col`, without materializing the row.
    #[must_use]
    pub fn cell_width_at(
        &self,
        arena: &[u8],
        offset: usize,
        col: usize,
    ) -> Option<u8> {
        match self {
            Self::Cells(m) => {
                let mut c = 0_usize;
                for cell in &m.cells {
                    let w = cell.width() as usize;
                    if w == 0 {
                        continue;
                    }
                    if col >= c && col < c + w {
                        return Some(cell.width());
                    }
                    c += w;
                }
                None
            }
            // Clustered lines fall back to materialization; the cursor line
            // is normally already cell-grid materialized.
            Self::Clustered(cl) => {
                let m = cl.visible_cells(arena, offset);
                let mut c = 0_usize;
                for cell in m.cells.iter() {
                    let w = cell.width() as usize;
                    if w == 0 {
                        continue;
                    }
                    if col >= c && col < c + w {
                        return Some(cell.width());
                    }
                    c += w;
                }
                None
            }
        }
    }

    /// [`Self::visible_cells`] into the caller's scratch buffers; the layout path
    /// runs it per line per frame.
    pub fn visible_cells_into(
        &self,
        arena: &[u8],
        offset: usize,
        out: &mut Materialized,
    ) {
        match self {
            Self::Clustered(cl) => cl.visible_cells_into(arena, offset, out),
            Self::Cells(m) => {
                // Skip wide continuation cells (stored as separate width-0 cells);
                // the extras table is shared by `extra_idx` and stays whole.
                out.cells.clear();
                out.wrapped = false;
                out.dead_len = 0;
                out.blank = false;
                match (&m.extras, out.extras.as_mut()) {
                    (None, _) => out.extras = None,
                    (Some(src), Some(dst)) => {
                        dst.clear();
                        dst.extend(src.iter().cloned());
                    }
                    (Some(src), None) => out.extras = Some(src.clone()),
                }
                out.cells.reserve(m.cells.len());
                let mut skip = 0_usize;
                for cell in &m.cells {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    out.cells.push(*cell);
                    if cell.width() > 1 {
                        skip = cell.width() as usize - 1;
                    }
                }
            }
        }
    }

    /// The hyperlink URL at cell column `col` (0-based), if any.
    #[must_use]
    pub fn hyperlink_at(
        &self,
        arena: &[u8],
        offset: usize,
        col: usize,
    ) -> Option<Arc<Hyperlink>> {
        let m = self.visible_cells(arena, offset);
        let mut c = 0;
        for cell in m.cells.iter() {
            if col >= c && col < c + cell.width() as usize {
                return cell
                    .extra_ref(m.extras_slice())
                    .and_then(|e| e.hyperlink.clone());
            }
            c += cell.width() as usize;
        }
        None
    }

    /// Split into visual rows of at most `max_cells`, breaking before a wide char
    /// rather than splitting it.
    #[must_use]
    pub fn soft_wrap(
        &self,
        arena: &[u8],
        offset: usize,
        max_cells: usize,
    ) -> Vec<Vec<Cell>> {
        let max_cells = max_cells.max(1);
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut cur: Vec<Cell> = Vec::new();
        let mut cur_cells = 0_usize;
        for cell in self.visible_cells(arena, offset) {
            let w = cell.width() as usize;
            if cur_cells + w > max_cells && !cur.is_empty() {
                rows.push(core::mem::take(&mut cur));
                cur_cells = 0;
            }
            cur.push(cell);
            cur_cells += w;
        }
        if !cur.is_empty() {
            rows.push(cur);
        }
        rows
    }

    #[inline]
    pub(crate) fn append_blanks(&mut self, n: usize) {
        match self {
            Self::Clustered(cl) => cl.append_blanks(n),
            Self::Cells(cells) => {
                for _ in 0..n {
                    cells.push(Cell::null());
                }
            }
        }
    }

    /// Grow to `target` cells with gap blanks (a cursor motion past the content).
    pub(crate) fn pad_to(&mut self, target: usize) {
        let len = self.len();
        if target > len {
            self.append_blanks(target - len);
        }
    }

    /// Grow to `target` cells with materialized blanks (CUF/CHT pad), not the
    /// implicit `start_col` gap.
    pub(crate) fn pad_materialized_to(&mut self, target: usize) {
        let len = self.len();
        if target > len {
            match self {
                Self::Clustered(cl) => {
                    cl.append_materialized_blanks(target - len);
                }
                Self::Cells(cells) => {
                    for _ in 0..(target - len) {
                        cells.push(Cell::null());
                    }
                }
            }
        }
    }

    /// Append a pure-ASCII run; the grid shape falls back to
    /// [`Self::append_run`].
    #[inline]
    pub(crate) fn append_ascii_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        text: &[u8],
        width: u16,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        match self {
            Self::Clustered(cl) => {
                let style = styles.intern(attrs);
                cl.append_ascii_run(
                    arena, offset, text, width, style, hyperlink,
                )
            }
            Self::Cells(_) => {
                let text =
                    std::str::from_utf8(text).expect("ASCII run is UTF-8");
                self.append_run(
                    arena, offset, styles, text, width, attrs, hyperlink,
                    false, false, None, false,
                )
            }
        }
    }

    /// Append a standalone width-2 run (CJK/kana/fullwidth/emoji-presentation,
    /// no ZWJ/VS/combining); the grid shape falls back to
    /// [`Self::append_run`].
    #[inline]
    pub(crate) fn append_wide_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        text: &str,
        width: u16,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        match self {
            Self::Clustered(cl) => {
                let style = styles.intern(attrs);
                cl.append_wide_run(
                    arena, offset, text, width, style, hyperlink,
                )
            }
            Self::Cells(_) => self.append_run(
                arena, offset, styles, text, width, attrs, hyperlink, false,
                false, None, false,
            ),
        }
    }

    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn append_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        text: &str,
        width: u16,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
        protected: bool,
        zwj_open: bool,
        widths: Option<&[u8]>,
        dfa: bool,
    ) -> u16 {
        match self {
            Self::Clustered(cl) => {
                let style = styles.intern(attrs);
                cl.append_run(
                    arena, offset, text, width, style, hyperlink, widths,
                    zwj_open, dfa,
                )
            }
            Self::Cells(cells) => {
                // A zero-width mark attaches to a base glyph, or is dropped. Gate on
                // the char's own width, not the caller's: the autowrap-off path
                // passes `width == 1` for a lone selector.
                let ch_width = text
                    .chars()
                    .next()
                    .map_or(0, |c| vtty_width::cell_width(c).unwrap_or(0));
                if width == 0 || ch_width == 0 {
                    // A lone zero-width mark (print's `write_at_cursor(mark, 0)`)
                    // attaches to the last base cell, not a fresh 1-cell mark.
                    let n = cells.len();
                    let lead = cont_lead(cells, n.saturating_sub(1));
                    let selector = vtty_width::Selector::from_char(
                        text.chars().next().unwrap_or('\0'),
                    );
                    if cells
                        .get(lead)
                        .is_some_and(|c| is_mark_base(c, selector))
                    {
                        // A ZWJ/VS after a non-emoji base is a stray (the
                        // DFA rejects it): drop.
                        if text.chars().next().is_some_and(|c| {
                            vtty_width::mark_is_stray(c, cells[lead].ch())
                        }) {
                            return 0;
                        }
                        // The first selector locks the width, VS16/VS15 widen or
                        // narrow, a second plain mark promotes, a plain mark
                        // appends.
                        return match cells.attach_mark(
                            lead, selector, text, protected, attrs, styles,
                        ) {
                            MarkAttach::Appended => 0,
                            MarkAttach::Promoted => 1,
                        };
                    }
                    // No base cell: a lone plain mark on an empty line is a
                    // standalone 1-cell glyph; a lone selector stays invisible.
                    if cells.is_empty() && selector.is_none() && !cells.blank {
                        let mut chars = text.chars();
                        let Some(first) = chars.next() else { return 0 };
                        let rest: String = chars.collect();
                        let combining = if rest.is_empty() {
                            None
                        } else {
                            Some(Arc::new(CompactString::from(rest)))
                        };
                        cells.push_glyph(
                            styles,
                            GlyphSpec {
                                attrs,
                                ch: first,
                                width: 1,
                                protected,
                                hyperlink,
                                combining,
                            },
                        );
                        return 1;
                    }
                    return 0;
                }
                // Sequence-aware widths (VS16, ZWJ, ri, keycap, tag), the model the
                // clustered paths and `flush` use. A per-char `max(1)` split a ZWJ
                // sequence into two wide cells on coerce.
                let widths = vtty_width::cell_widths(text);
                let mut chars = text.chars().zip(widths.iter()).peekable();
                // An open trailing ZWJ makes the run's first char a 0-cell
                // continuation (UAX #29 GB9), and the coerced path must merge it
                // like `append_run`, or the family keeps a fresh 2-cell glyph.
                let skip_lead = if zwj_open {
                    cells.open_zwj_lead(&[cells.len().saturating_sub(1)])
                } else {
                    None
                };
                let mut skip_first = skip_lead.is_some()
                    && text
                        .chars()
                        .next()
                        .is_some_and(vtty_width::is_zwj_target);
                // The merge drops the first char's cells, so the reported advance
                // shrinks by the same amount.
                let mut written = width;
                while let Some((c, &w0)) = chars.next() {
                    let w = w0.max(1) as u8;
                    let mut combining = CompactString::default();
                    collect_combining(&mut chars, &mut combining);
                    if skip_first {
                        // A 0-cell continuation: append it and its marks to the
                        // base, leaving the count unchanged. Subtract the DFA width
                        // `w`, which folds a trailing VS16 in (seed-23).
                        skip_first = false;
                        written = written.saturating_sub(w as u16);
                        if let Some(lead) = skip_lead {
                            cells.merge_zwj_cont(lead, c, &mut combining);
                        }
                        continue;
                    }
                    let combining = if combining.is_empty() {
                        None
                    } else {
                        Some(Arc::new(combining))
                    };
                    cells.push_glyph(
                        styles,
                        GlyphSpec {
                            attrs,
                            ch: c,
                            width: w,
                            protected,
                            hyperlink: hyperlink.clone(),
                            combining,
                        },
                    );
                    if w > 1 {
                        cells.push(Cell::pad(0, protected));
                    }
                }
                written
            }
        }
    }

    /// Switch to the cell grid: the one-time cost of a mid-line edit.
    pub(crate) fn coerce_to_cells(&mut self, arena: &[u8], offset: usize) {
        if let Self::Clustered(cl) = self {
            let m = cl.to_cells(arena, offset);
            *self = Self::Cells(m);
        }
    }

    /// [`Self::coerce_to_cells`] returning the grid, which a coerced line always
    /// is.
    pub(crate) fn coerce_cells(
        &mut self,
        arena: &[u8],
        offset: usize,
    ) -> &mut Materialized {
        self.coerce_to_cells(arena, offset);
        match self {
            Self::Cells(cells) => cells,
            Self::Clustered(_) => {
                unreachable!("coerce_to_cells materializes")
            }
        }
    }

    /// Write one cell at `x`, coercing for a mid-line write. `mark_before` reports
    /// a width-0 mark attached left of the cursor.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn set_cell(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
        write: CellWrite,
    ) -> (u8, bool) {
        let CellWrite {
            x,
            ch,
            combining,
            width,
            attrs,
            hyperlink,
            protected,
            prefer_before,
        } = write;
        if let Self::Clustered(cl) = self {
            // Pad implied blanks up to `x`, then append if we're still at
            // the end: the append hot path stays clustered.
            let pad = (x as u32).saturating_sub(cl.len);
            if pad > 0 {
                cl.append_blanks(pad as usize);
            }
            if cl.len == x as u32 {
                let style = styles.intern(attrs);
                // Encode the char into a stack buffer: no String alloc per
                // cell write.
                let mut buf = [0_u8; 4];
                let encoded = ch.encode_utf8(&mut buf);
                let w = cl.append_run(
                    arena,
                    offset,
                    encoded,
                    width as u16,
                    style,
                    hyperlink,
                    None,
                    false,
                    true,
                );
                // 2 = written as a standalone cell (w > 0), 1 = attached (0).
                return (if w > 0 { 2 } else { 1 }, false);
            }
            // Mid-line edit: switch to the editable shape once.
            let m = cl.to_cells(arena, offset);
            *self = Self::Cells(m);
        }
        if let Self::Cells(cells) = self {
            // A zero-width mark attaches to the base at the cursor, else the one
            // before it; a space is never a base, so a mark on one moves on or
            // drops.
            if vtty_width::cell_width(ch) == Some(0) {
                return cells.set_mark_cell(
                    x,
                    ch,
                    &combining,
                    attrs,
                    &hyperlink,
                    protected,
                    prefer_before,
                    styles,
                );
            }
            // Writing over a cell breaks any wide char it belongs to, and a wide
            // glyph also covers the next cell, so an orphaned continuation there
            // must be cleared too.
            clear_wide_cells(cells, x, &Cell::null());
            if width > 1 {
                clear_wide_cells(cells, x + 1, &Cell::null());
            }
            cells.extend_nulls(x + 1);
            cells.set_glyph(
                styles,
                x,
                GlyphSpec {
                    attrs,
                    ch,
                    width,
                    protected,
                    hyperlink: hyperlink.clone(),
                    combining,
                },
            );
            if width > 1 {
                cells.extend_nulls(x + 2);
                cells[x + 1] = Cell::pad(0, protected);
            }
            return (1, false);
        }
        (0, false)
    }

    /// Overwrite one cell with a plain ASCII char, skipping [`Self::set_cell`]'s
    /// combining and width gates. The caller guarantees `x < len()`.
    pub(crate) fn set_ascii_cell(
        &mut self,
        arena: &[u8],
        offset: usize,
        styles: &mut StyleSet,
        x: usize,
        ch: u8,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
        protected: bool,
    ) {
        if let Self::Clustered(cl) = self {
            let m = cl.to_cells(arena, offset);
            *self = Self::Cells(m);
        }
        let Self::Cells(cells) = self else {
            unreachable!("coerced to Cells above");
        };
        clear_wide_cells(cells, x, &Cell::null());
        cells.extend_nulls(x + 1);
        // Default-pen, no-hyperlink overwrite: skip the style intern and
        // the extras allocation (both resolve to 0).
        if attrs == Attrs::DEFAULT && hyperlink.is_none() {
            cells[x] = Cell::glyph_with_extra(ch as char, 0, 1, protected, 0);
        } else {
            cells.set_glyph(
                styles,
                x,
                GlyphSpec {
                    attrs,
                    ch: ch as char,
                    width: 1,
                    protected,
                    hyperlink,
                    combining: None,
                },
            );
        }
    }
}

/// Materialize plain text with default attrs (disk-archived scrollback).
#[cfg(test)]
#[path = "../../tests/line/size.rs"]
mod size_tests;
