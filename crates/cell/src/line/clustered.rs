// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The clustered line shape: contiguous text + attribute runs + per-char
//! widths, recorded at write time.

use core::range::Range;
use std::sync::Arc;

use compact_str::CompactString;
use smallvec::SmallVec;

use jetfish_command::Hyperlink;
use jetfish_log::trace;

use super::Materialized;
use super::cell::Cell;

/// Sentinel for [`Cluster::extra_idx`]: no hyperlink, styles or widths record.
const NO_EXTRA: u32 = u32::MAX;

/// Rare per-cluster data (hyperlink, per-char styles, widths), indexed from
/// [`Cluster::extra_idx`] so the hot cluster carries none of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClusterExtra {
    hyperlink: Option<Arc<Hyperlink>>,
    styles: Option<Vec<u16>>,
    /// Per-char widths, hoisted out of [`Cluster`] so it stays 16 bytes.
    widths: Option<SmallVec<u8, 8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cluster {
    pub(crate) cell_width: u16,
    /// Bytes of this cluster's text in the shared buffer (0 for a gap). `u32`
    /// bounds a run at 64 KB, past any real line.
    pub(crate) text_len: u32,
    /// Interned style id (0 = blank), not the raw 8-byte `Attrs`.
    pub(crate) style: u16,
    /// A gap of `cell_width` blank cells: spaces reconstructed on read, with no
    /// text stored.
    pub(crate) blank: bool,
    /// Whether the text holds a non-ASCII byte, so the read path cannot take the
    /// ASCII fast path.
    pub(crate) non_ascii: bool,
    /// Whether a run's DFA width differs from its single-char width (a selector,
    /// emoji, keycap, ri, tag or Jamo run). Read only when the widths are
    /// skipped.
    pub(crate) dfa: bool,
    /// Index into `extras`, or [`NO_EXTRA`] when the cluster has neither a
    /// hyperlink, a styled mark, nor a widths record.
    extra_idx: u32,
}

impl Cluster {
    /// A gap of `cell_width` blank cells: spaces, no text, default attrs.
    #[inline]
    pub(crate) const fn blank(cell_width: u16, style: u16) -> Self {
        Self {
            cell_width,
            text_len: 0,
            style,
            blank: true,
            non_ascii: false,
            dfa: false,
            extra_idx: NO_EXTRA,
        }
    }

    /// A text cluster: `text_len` bytes over `cell_width` cells, no emoji
    /// folding.
    #[inline]
    pub(crate) const fn text(
        cell_width: u16,
        text_len: u32,
        style: u16,
        extra_idx: u32,
    ) -> Self {
        Self {
            cell_width,
            text_len,
            style,
            blank: false,
            non_ascii: false,
            dfa: false,
            extra_idx,
        }
    }

    #[inline]
    pub(crate) const fn hyperlink<'a>(
        &self,
        extras: &'a [ClusterExtra],
    ) -> Option<&'a Arc<Hyperlink>> {
        if self.extra_idx == NO_EXTRA {
            return None;
        }
        extras[self.extra_idx as usize].hyperlink.as_ref()
    }

    /// Whether this cluster's hyperlink matches `link`. The no-link case
    /// short-circuits, and linked runs share the pen's `Arc`, so pointer
    /// equality decides.
    #[inline]
    pub(crate) fn link_matches(
        &self,
        extras: &[ClusterExtra],
        link: Option<&Arc<Hyperlink>>,
    ) -> bool {
        if self.extra_idx == NO_EXTRA {
            return link.is_none();
        }
        match (extras[self.extra_idx as usize].hyperlink.as_ref(), link) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a == b,
        }
    }

    /// Whether a per-char widths record exists.
    #[inline]
    pub(crate) const fn has_widths(&self, extras: &[ClusterExtra]) -> bool {
        self.extra_idx != NO_EXTRA
            && extras[self.extra_idx as usize].widths.is_some()
    }

    /// Allocate (or reuse) this cluster's side-table slot.
    #[inline]
    fn ensure_extra(&mut self, extras: &mut Vec<ClusterExtra>) {
        if self.extra_idx != NO_EXTRA {
            return;
        }
        extras.push(ClusterExtra {
            hyperlink: None,
            styles: None,
            widths: None,
        });
        self.extra_idx = (extras.len() - 1) as u32;
    }

    /// Whether a per-char style record exists (a styled 0-width mark merged).
    #[inline]
    pub(crate) const fn has_styles(&self, extras: &[ClusterExtra]) -> bool {
        self.extra_idx != NO_EXTRA
            && extras[self.extra_idx as usize].styles.is_some()
    }

    /// The per-char style ids, if recorded.
    #[inline]
    pub(crate) fn styles<'a>(&self, extras: &'a [ClusterExtra]) -> &'a [u16] {
        if self.extra_idx == NO_EXTRA {
            return &[];
        }
        extras[self.extra_idx as usize].styles.as_deref().unwrap_or(&[])
    }

    /// Record a 0-width mark's own style, so a later promotion hands it back
    /// (the seed-14 red-pen case).
    fn record_mark_style(
        &mut self,
        prefix_chars: usize,
        mark_style: u16,
        extras: &mut Vec<ClusterExtra>,
    ) {
        self.ensure_extra(extras);
        let styles = extras[self.extra_idx as usize]
            .styles
            .get_or_insert_with(Vec::new);
        while styles.len() < prefix_chars {
            styles.push(self.style);
        }
        styles.push(mark_style);
        trace!(
            "mark_style",
            "self.style={} mark_style={mark_style} prefix_chars={prefix_chars} -> {:?}",
            self.style,
            styles
        );
    }

    #[inline]
    pub(crate) fn widths<'a>(&self, extras: &'a [ClusterExtra]) -> &'a [u8] {
        if self.extra_idx == NO_EXTRA {
            return &[];
        }
        extras[self.extra_idx as usize].widths.as_deref().unwrap_or(&[])
    }

    /// Overwrite the per-char widths.
    fn set_widths(&mut self, widths: Vec<u8>, extras: &mut Vec<ClusterExtra>) {
        self.ensure_extra(extras);
        extras[self.extra_idx as usize].widths = Some(SmallVec::from(widths));
    }

    /// Append per-char widths; an empty record stays `None`.
    #[inline]
    fn extend_widths(
        &mut self,
        iter: impl IntoIterator<Item = u8>,
        extras: &mut Vec<ClusterExtra>,
    ) {
        self.ensure_extra(extras);
        extras[self.extra_idx as usize]
            .widths
            .get_or_insert_with(SmallVec::new)
            .extend(iter);
    }

    /// Promote the last width-0 mark to a 1-cell glyph when a space precedes it,
    /// so a second mark has a base. Returns whether it happened.
    fn promote_mark_after_space(
        &mut self,
        tail: &str,
        extras: &mut [ClusterExtra],
    ) -> bool {
        if self.extra_idx == NO_EXTRA {
            return false;
        }
        let Some(widths) = extras[self.extra_idx as usize].widths.as_mut()
        else {
            return false;
        };
        let n = widths.len();
        if n < 2 || widths[n - 1] != 0 {
            return false;
        }
        // The char before the last mark is the second-to-last char (`n ==
        // char count`); walk it from the end instead of collecting a Vec.
        if tail.chars().rev().nth(1) != Some(' ') {
            return false;
        }
        widths[n - 1] = 1;
        self.cell_width += 1;
        true
    }
}

// ClusteredLine: append-optimized shape

/// A contiguous-text line: text plus attribute runs measured in cells.
/// Append-only while streaming.
#[derive(Clone, Debug, PartialEq)]
pub struct ClusteredLine {
    /// Byte range into the screen's shared text arena (logical).
    pub(crate) range: Range<usize>,
    /// Attribute runs. Inline up to 1: 99.99% of nvim's lines carry 0 or 1
    /// (74k measured), so the common line never allocates for them.
    pub(crate) clusters: SmallVec<Cluster, 1>,
    /// The rare hyperlink, style and widths records, indexed by
    /// [`Cluster::extra_idx`]; empty for the common case.
    pub(crate) extras: Vec<ClusterExtra>,
    /// Leading gap of blank cells (the raw-LF pad past the content). A count, not
    /// a cluster: 2 B in the tail padding keeps a one-cluster line inline.
    pub(crate) start_col: u16,
    /// Total length measured in cells.
    pub(crate) len: u32,
    /// Linewrapped: the content continues on the next row.
    pub(crate) wrapped: bool,
    /// This row's leading gap is a blank (a dropped mark materialized it), so a
    /// later lone mark drops rather than standing alone.
    pub(crate) blank: bool,
}

impl ClusteredLine {
    pub(crate) const fn new() -> Self {
        Self {
            range: Range { start: 0, end: 0 },
            clusters: SmallVec::new(),
            extras: Vec::new(),
            start_col: 0,
            len: 0,
            wrapped: false,
            blank: false,
        }
    }

    /// Allocate a side-table slot for a hyperlink, or [`NO_EXTRA`].
    #[inline]
    fn hyperlink_extra(&mut self, hyperlink: Option<Arc<Hyperlink>>) -> u32 {
        if hyperlink.is_none() {
            return NO_EXTRA;
        }
        self.extras.push(ClusterExtra {
            hyperlink,
            styles: None,
            widths: None,
        });
        (self.extras.len() - 1) as u32
    }

    /// A full-width blank line: one gap cluster of `width` cells, 1/15th the
    /// memory of a cell grid.
    pub(crate) fn blank(width: usize, style: u16) -> Self {
        let mut line = Self::new();
        line.push_cluster(Cluster::blank(width as u16, style));
        line.len = width as u32;
        line
    }

    /// Whether the line is already the full-width blank for `style`.
    #[inline]
    pub(crate) fn is_blank(&self, style: u16, width: usize) -> bool {
        self.shape() == Self::blank_shape(style, width)
    }

    /// The blank shape's key, packed like [`Self::shape`].
    #[inline]
    const fn blank_shape(style: u16, width: usize) -> u64 {
        // `range` is `0..0`, `start_col` 0, `len` = width, no flags, one
        // cluster of `width` cells with no text, the given style.
        (width as u64) << 32 | ((style as u64) << 8) | (width as u64)
    }

    /// Pack the blank test's state into one key, laid out like
    /// [`Self::blank_shape`].
    #[inline]
    fn shape(&self) -> u64 {
        let (cw, tl, st, blank, extra) = match &self.clusters[..] {
            [c] => (
                c.cell_width as u64,
                c.text_len as u64,
                c.style as u64,
                c.blank as u64,
                c.extra_idx as u64,
            ),
            _ => return u64::MAX,
        };
        if self.start_col != 0
            || self.wrapped
            || self.blank
            || self.range.start != 0
            || self.range.end != 0
            || cw != self.len as u64
            || tl != 0
            || blank != 1
            || extra != 0
        {
            return u64::MAX;
        }
        (self.len as u64) << 32 | (st << 8) | cw
    }

    /// Reset to a full-width blank in place, reusing the cluster: a clear
    /// replaces the viewport every frame.
    pub(crate) fn reset_to_blank(&mut self, style: u16, width: usize) {
        // Fast exit for the repeated-clear shape: one full-width blank cluster
        // of the same style. The post-state below is the gate, so skipping is
        // always correct.
        if self.start_col == 0
            && self.len == width as u32
            && !self.wrapped
            && !self.blank
            && self.range.start == 0
            && self.range.end == 0
            && self.clusters.len() == 1
            && let Some(c) = self.clusters.first()
            && c.cell_width == width as u16
            && c.text_len == 0
            && c.style == style
            && c.blank
            && c.extra_idx == NO_EXTRA
        {
            return;
        }
        self.start_col = 0;
        self.len = width as u32;
        self.wrapped = false;
        self.blank = false;
        self.range = Range { start: 0, end: 0 };
        // Reuse the first cluster slot as the blank, dropping the rest in place:
        // a `push_cluster` per row would re-run the reserve check.
        self.clusters.truncate(1);
        match self.clusters.first_mut() {
            Some(c) => {
                c.cell_width = width as u16;
                c.text_len = 0;
                c.style = style;
                c.blank = true;
                c.non_ascii = false;
                c.dfa = false;
                c.extra_idx = NO_EXTRA;
            }
            None => self.push_cluster(Cluster::blank(width as u16, style)),
        }
    }

    /// Push a cluster, growing to 8 on the first spill so a style-heavy line
    /// doubles 8→16→… instead of 2→4→….
    #[inline]
    fn push_cluster(&mut self, c: Cluster) {
        if self.clusters.len() == self.clusters.capacity() {
            let next = (self.clusters.capacity() * 2).max(8);
            self.clusters.reserve(next - self.clusters.len());
        }
        self.clusters.push(c);
    }

    /// No-op: the scrollback trim reclaims the slack. Shrinking here
    /// reallocated every frozen SGR line.
    pub(crate) const fn freeze(&mut self) {}

    /// Whether the cluster vec spilled to the heap, the only state [`Self::freeze`]
    /// could reclaim.
    #[inline]
    pub(crate) const fn clusters_spilled(&self) -> bool {
        self.clusters.spilled()
    }

    /// Drop trailing gap clusters so `len` reflects the content end; a no-op when
    /// the tail is text.
    pub(crate) fn truncate_trailing_blanks(&mut self) {
        // Only default-styled blanks are implicit padding; a styled blank (ED/EL,
        // BCE) is erased content, so an append past it overwrites in place.
        while let Some(last) = self.clusters.last() {
            if last.blank && last.style == 0 {
                self.len -= last.cell_width as u32;
                self.clusters.pop();
            } else {
                break;
            }
        }
    }

    /// Shrink the single gap cluster to the cursor column (EL0 on a cleared
    /// line); false when the line is not that shape.
    pub(crate) fn truncate_to_end_blank(&mut self, x: usize) -> bool {
        if self.clusters.len() != 1 || !self.clusters[0].blank {
            return false;
        }
        if x >= self.len as usize {
            return true;
        }
        let w = x as u32;
        if w == 0 {
            self.clusters.clear();
            self.len = 0;
            self.start_col = 0;
            self.wrapped = false;
            self.blank = false;
        } else {
            self.clusters[0].cell_width = w as u16;
            self.len = w;
        }
        true
    }

    /// Trim to `x` cells (EL0 with the default pen) when the cut lands on a
    /// cluster boundary; a straddling wide glyph is the cell path's job.
    pub(crate) fn truncate_to_end(&mut self, x: usize) -> bool {
        if x >= self.len as usize {
            return true;
        }
        let x32 = x as u32;
        // The cut eats the leading gap: no clusters survive.
        if x32 <= u32::from(self.start_col) {
            self.clusters.clear();
            self.extras.clear();
            self.range.start = self.range.end;
            self.start_col = x as u16;
            self.len = x32;
            self.wrapped = false;
            if x == 0 {
                self.blank = false;
            }
            return true;
        }
        let mut cum = u32::from(self.start_col);
        let mut keep = self.clusters.len();
        for (i, c) in self.clusters.iter().enumerate() {
            let end = cum + u32::from(c.cell_width);
            if end > x32 {
                return false;
            }
            cum = end;
            if end == x32 {
                keep = i + 1;
                break;
            }
        }
        if cum != x32 {
            return false;
        }
        let dropped: usize =
            self.clusters[keep..].iter().map(|c| c.text_len as usize).sum();
        self.clusters.truncate(keep);
        self.range.end -= dropped;
        self.len = x32;
        self.wrapped = false;
        true
    }

    /// The line text as `&str`.
    #[inline]
    pub(crate) fn as_str<'a>(
        &self,
        arena: &'a [u8],
        offset: usize,
    ) -> &'a str {
        let slice = &arena[offset + self.range.start..offset + self.range.end];
        std::str::from_utf8(slice).expect("text arena is always valid UTF-8")
    }

    /// The tail cluster's text: its last `text_len` bytes of the line.
    #[inline]
    fn cluster_prefix(
        range: Range<usize>,
        arena: &[u8],
        offset: usize,
        text_len: u32,
    ) -> &str {
        let end = range.end;
        let start = end - text_len as usize;
        std::str::from_utf8(&arena[offset + start..offset + end])
            .expect("text arena is always valid UTF-8")
    }

    /// Return the range len.
    pub const fn range_len(&self) -> usize {
        self.range.end.saturating_sub(self.range.start)
    }

    /// Diagnostic: stored text bytes (gaps are implicit) and cluster count.
    #[doc(hidden)]
    #[must_use]
    pub const fn stored_len(&self) -> (usize, usize) {
        (self.range_len(), self.clusters.len())
    }

    /// Diagnostic: the number of gap clusters, i.e. the implicit pad past the
    /// content.
    #[doc(hidden)]
    #[must_use]
    pub fn blank_clusters(&self) -> usize {
        usize::from(self.start_col > 0)
            + self.clusters.iter().filter(|c| c.blank).count()
    }

    /// Append `text` and extend the tail cluster. Re-appends when the tail left
    /// the arena tail, so the line stays one contiguous range.
    #[inline]
    fn ensure_tail(&mut self, arena: &mut Vec<u8>, offset: usize) {
        let tail = arena.len() - offset;
        if self.range.start == 0 && self.range.end == 0 {
            if tail > 0 {
                self.range.start = tail;
                self.range.end = tail;
            }
        } else if self.range.end != tail {
            let text = arena
                [offset + self.range.start..offset + self.range.end]
                .to_vec();
            arena.reserve(text.len());
            arena.extend_from_slice(&text);
            self.range.start = tail;
            self.range.end = tail + text.len();
        }
    }

    fn push_text(&mut self, arena: &mut Vec<u8>, offset: usize, text: &str) {
        self.ensure_tail(arena, offset);
        arena.extend_from_slice(text.as_bytes());
        self.range.end += text.len();
        let Some(last) = self.clusters.last_mut() else { return };
        last.text_len = last.text_len.saturating_add(text.len() as u32);
    }

    /// [`Self::push_text`] for a caller that already holds the tail cluster;
    /// associated so `clusters` and `text` borrow separately.
    #[inline]
    fn push_text_into(buf: &mut Vec<u8>, text: &[u8], last: &mut Cluster) {
        buf.extend_from_slice(text);
        last.text_len = last.text_len.saturating_add(text.len() as u32);
    }

    /// Whether an ASCII append can skip the trailing-blank and ZWJ prep: the
    /// tail is non-blank and ASCII. Conservative, so a non-ASCII tail without a
    /// ZWJ still takes the slow path.
    #[inline]
    pub(crate) fn tail_clean_for_ascii(&self) -> bool {
        match self.clusters.last() {
            None => true,
            Some(last) => !last.blank && !last.non_ascii,
        }
    }

    /// Whether the last non-blank cluster ends in an open ZWJ, the state
    /// [`Self::append_run`] merges a target into.
    pub(crate) fn trailing_zwj(&self, arena: &[u8], offset: usize) -> bool {
        let Some(last) = self.clusters.last() else {
            return false;
        };
        if last.blank || last.text_len == 0 {
            return false;
        }
        // Pure-ASCII cluster: every char is a 1-cell ASCII char, so no
        // ZWJ/VS tail: the O(1) flag replaces the first_non_ascii scan.
        if !last.non_ascii {
            return false;
        }
        // A trailing ZWJ/VS is 0-width, so a non-zero last width proves no open
        // joiner and the char scan is skippable. Needs a stored record.
        if last.has_widths(&self.extras)
            && last.widths(&self.extras).last() != Some(&0)
        {
            return false;
        }
        let line = self.as_str(arena, offset);
        let start = line.len().saturating_sub(last.text_len as usize);
        let tail = &line[start..];
        // The joiner is open when the tail is a ZWJ plus only 0-width marks: a
        // combining mark continues it, so the next width-consuming non-target
        // breaks it (the 18 B `❤ VS16 REP ́ ZWJ ̣ J`).
        let rev = tail.chars().rev();
        for c in rev {
            let sel = vtty_width::Selector::from_char(c);
            if sel.is_zwj() {
                return true;
            }
            if sel.is_vs() {
                return false;
            }
            if vtty_width::is_zero_width(c) {
                continue;
            }
            return false;
        }
        false
    }

    /// Append a pure-ASCII run, skipping [`Self::append_run`]'s emoji checks.
    #[inline]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn append_ascii_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &[u8],
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        debug_assert!(text.is_ascii(), "cluster text must be ASCII");

        // Merge when the tail has the same attrs and hyperlink; without a trailing
        // ZWJ an ASCII char is never a 0-cell continuation.
        let merged = match self.clusters.last_mut() {
            Some(last)
                if !last.blank
                    && last.style == style
                    && last.link_matches(&self.extras, hyperlink.as_ref()) =>
            {
                last.cell_width += width;
                if last.has_widths(&self.extras) {
                    last.extend_widths(
                        std::iter::repeat_n(1, text.len()),
                        &mut self.extras,
                    );
                }
                true
            }
            _ => false,
        };
        if !merged {
            let extra_idx = self.hyperlink_extra(hyperlink);
            self.push_cluster(Cluster::text(width, 0, style, extra_idx));
        }
        // The tail cluster is the one we just merged into or pushed.
        self.ensure_tail(arena, offset);
        let last = self.clusters.last_mut().expect("push above");
        Self::push_text_into(arena, text, last);
        self.range.end += text.len();
        self.len += width as u32;
        width
    }

    /// Append a standalone width-2 run (CJK/kana/fullwidth/emoji-presentation,
    /// no ZWJ/VS/combining), skipping [`Self::append_run`]'s mark/ZWJ/selector
    /// machinery.
    #[inline]
    pub(crate) fn append_wide_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &str,
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        debug_assert!(!text.is_ascii(), "wide-run text must be non-ASCII");
        debug_assert_eq!(
            width as usize,
            text.chars().count() * 2,
            "standalone width-2 run"
        );
        // Merge when the tail has the same attrs/hyperlink and no DFA
        // folding: a standalone width-2 char never continues a ZWJ/VS.
        let merged = match self.clusters.last_mut() {
            Some(last)
                if !last.blank
                    && !last.dfa
                    && last.style == style
                    && last.link_matches(&self.extras, hyperlink.as_ref()) =>
            {
                last.cell_width += width;
                if last.has_widths(&self.extras) {
                    last.extend_widths(
                        std::iter::repeat_n(2, text.chars().count()),
                        &mut self.extras,
                    );
                } else {
                    last.non_ascii = true;
                }
                true
            }
            _ => false,
        };
        if !merged {
            let extra_idx = self.hyperlink_extra(hyperlink);
            self.push_cluster(Cluster::text(width, 0, style, extra_idx));
            self.clusters.last_mut().expect("push above").non_ascii = true;
        }
        self.ensure_tail(arena, offset);
        let last = self.clusters.last_mut().expect("push above");
        Self::push_text_into(arena, text.as_bytes(), last);
        self.range.end += text.len();
        self.len += width as u32;
        width
    }

    /// Materialize a cluster's text as its per-char widths: 1 per byte when
    /// ASCII, else the whole-text DFA.
    fn materialize_prefix(
        cluster: &mut Cluster,
        prefix: &str,
        extras: &mut Vec<ClusterExtra>,
    ) {
        if prefix.is_ascii() {
            cluster
                .extend_widths(std::iter::repeat_n(1, prefix.len()), extras);
        } else {
            cluster.extend_widths(
                vtty_width::cell_widths(prefix).into_iter().map(|w| w as u8),
                extras,
            );
        }
    }

    /// Record `text`'s per-char widths (`prefix` is the cluster's text before
    /// this run). A non-ASCII run with no record skips the store and re-derives
    /// on read.
    pub(crate) fn extend_widths(
        cluster: &mut Cluster,
        prefix: &str,
        text: &str,
        width: u16,
        widths: Option<&[u8]>,
        dfa: bool,
        extras: &mut Vec<ClusterExtra>,
    ) {
        if width == 0 {
            if !cluster.has_widths(extras) {
                Self::materialize_prefix(cluster, prefix, extras);
            }
            cluster.non_ascii = true;
            cluster.extend_widths(
                std::iter::repeat_n(0, text.chars().count()),
                extras,
            );
            return;
        }
        if text.is_ascii() {
            if cluster.has_widths(extras) {
                cluster
                    .extend_widths(std::iter::repeat_n(1, text.len()), extras);
            }
            return;
        }
        // The non-ASCII run.
        let owned: Vec<u8>;
        let ws: &[u8] = match widths {
            Some(w) => w,
            None => {
                owned = vtty_width::cell_widths(text)
                    .into_iter()
                    .map(|w| w as u8)
                    .collect();
                &owned
            }
        };
        if !cluster.has_widths(extras) {
            cluster.non_ascii = true;
            cluster.dfa |= dfa;
            return;
        }
        cluster.extend_widths(ws.iter().copied(), extras);
    }

    /// Convert the last gap cell to a space cluster, so a plain mark can attach
    /// as `set_cell` does mid-line.
    fn space_base_from_blank(&mut self, arena: &mut Vec<u8>, offset: usize) {
        self.ensure_tail(arena, offset);
        // Pop the last blank cell (from the leading `start_col` count or a
        // blank cluster), then append a 1-cell space cluster for the mark.
        let style = if self.clusters.is_empty() {
            if self.start_col > 0 {
                self.start_col -= 1;
            }
            0
        } else {
            let last = self.clusters.last_mut().expect("non-empty");
            let style = last.style;
            if last.cell_width > 1 {
                last.cell_width -= 1;
            } else {
                self.clusters.pop();
            }
            style
        };
        self.push_cluster(Cluster::text(1, 1, style, NO_EXTRA));
        arena.push(b' ');
        self.range.end += 1;
    }

    /// Append a whole run (uniform attributes + hyperlink) as one cluster.
    /// O(1) when the attrs and hyperlink match the tail cluster.
    #[inline]
    pub(crate) fn append_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &str,
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
        widths: Option<&[u8]>,
        zwj_open: bool,
        dfa: bool,
    ) -> u16 {
        // A zero-width mark with no visible base is dropped. Gate on the char's
        // own width, not the caller's cell count (autowrap-off writes a lone
        // selector as one cell).
        let first = text.chars().next().unwrap_or(' ');
        let ch_width = vtty_width::cell_width(first).unwrap_or(0);
        let mut promoted = false;
        if ch_width == 0
            && let Some(cells) = self.append_zero_width_mark(
                arena,
                offset,
                text,
                first,
                style,
                &hyperlink,
                &mut promoted,
            )
        {
            return cells;
        }
        // A trailing ZWJ/VS makes the run's first char a 0-cell continuation
        // (UAX #29 GB9: a control does not break), so the naive `width`
        // over-counts. The same scan is the merge guard, so it cannot be gated
        // on `zwj_open`.
        let trailing_selector = self.trailing_zwj(arena, offset);
        let (text, width, widths, rebound) = if let Some((t, w, ws)) = self
            .rebind_zwj_cont(
                arena,
                offset,
                text,
                width,
                widths,
                zwj_open,
                trailing_selector,
            ) {
            (t, w, ws, true)
        } else {
            (text, width, widths, false)
        };
        // The merge gate keys off the current first char: a 0-width mark merges,
        // but a width-consuming char after an open ZWJ merges only if it is a ZWJ
        // target. A keycap base (`9`) breaks it (the 10 B).
        let cur = text.chars().next().unwrap_or(' ');
        // Without a rebind `cur` is the original `first`, whose width is already
        // known: skip the second property lookup on the hot path.
        let cur_width = if rebound {
            vtty_width::cell_width(cur).unwrap_or(0)
        } else {
            ch_width
        };
        let is_target = vtty_width::is_zwj_target(cur);
        // One `last_mut` lookup serves the merge check and the width bump. A text
        // run never merges into a gap run, and a 0-width mark always merges into
        // the last non-blank cluster.
        let merged = match self.clusters.last_mut() {
            Some(last)
                if !last.blank
                    && (cur_width == 0
                        || (last.style == style
                            && last.link_matches(&self.extras, hyperlink.as_ref())
                            // A fresh base after a closed trailing ZWJ/VS must not
                            // merge: the DFA would re-join it as a 0-cell
                            // continuation and `to_cells` would drop its cells
                            // (the 58 B `❤ VS16 ZWJ ESC h 👩`).
                            && !(trailing_selector && !(zwj_open && is_target)))) =>
            {
                // The cluster's text before this run: only a 0-width mark needs it,
                // so compute it lazily and let the merge hot paths skip the arena
                // slice.
                let prefix = if cur_width == 0 {
                    Self::cluster_prefix(
                        self.range,
                        arena,
                        offset,
                        last.text_len,
                    )
                } else {
                    ""
                };
                if cur_width == 0 && last.style != style {
                    let prefix_chars = if last.has_widths(&self.extras) {
                        last.widths(&self.extras).len()
                    } else if last.non_ascii {
                        vtty_width::cell_widths(prefix).len()
                    } else {
                        last.text_len as usize
                    };
                    last.record_mark_style(
                        prefix_chars,
                        style,
                        &mut self.extras,
                    );
                }
                last.cell_width += width;
                Self::extend_widths(
                    last,
                    prefix,
                    text,
                    width,
                    widths,
                    dfa,
                    &mut self.extras,
                );
                true
            }
            _ => false,
        };
        if !merged {
            let extra_idx = self.hyperlink_extra(hyperlink);
            self.push_cluster(Cluster::text(width, 0, style, extra_idx));
            if let Some(last) = self.clusters.last_mut() {
                Self::extend_widths(
                    last,
                    "",
                    text,
                    width,
                    widths,
                    dfa,
                    &mut self.extras,
                );
            }
        }
        self.push_text(arena, offset, text);
        // A VS16/VS15 selector changes the base's width retroactively (VS16 widens
        // a text-default emoji, VS15 narrows an emoji); a ZWJ or combining mark
        // does not.
        let is_selector =
            crate::line::is_vs_selector(text.chars().next().unwrap_or('\0'));
        self.account_width(
            arena,
            offset,
            merged,
            width,
            is_selector,
            trailing_selector,
        );
        width.saturating_add(promoted as u16)
    }

    /// Attach or drop a zero-width mark at the base, handling the gap, lone-mark
    /// and space-then-two-marks promotions. `Some(cells)` means the run is
    /// consumed.
    fn append_zero_width_mark(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &str,
        first: char,
        style: u16,
        hyperlink: &Option<Arc<Hyperlink>>,
        promoted: &mut bool,
    ) -> Option<u16> {
        let is_selector = crate::line::is_selector(first);
        // A blank gap between cursor and base breaks the grapheme. A selector there
        // is stray; a plain mark converts the last blank to a space base (the
        // `be59b297` fix).
        let last_blank = self.clusters.last().is_some_and(|c| c.blank)
            || (self.clusters.is_empty() && self.start_col > 0);
        if last_blank && !is_selector {
            self.space_base_from_blank(arena, offset);
        }
        // The nearest visible base (skip 0-width marks: `❤+VS16`'s base
        // is `❤`, not the selector); a mark attaches to it (UAX #29 GB9).
        let last_visible = self
            .as_str(arena, offset)
            .chars()
            .rev()
            .find(|&c| !vtty_width::is_zero_width(c));
        // A plain mark with no cell and no gap (a blank line) is a standalone
        // 1-cell glyph. Gate on the DFA width, not `!is_selector`: U+FFA0 stays
        // 0-cell.
        if !is_selector
            && self.len == 0
            && self.start_col == 0
            && !self.blank
            && vtty_width::cell_widths(text).first().copied() == Some(1)
        {
            let extra_idx = self.hyperlink_extra(hyperlink.clone());
            self.push_cluster(Cluster {
                non_ascii: true,
                dfa: true,
                ..Cluster::text(1, 0, style, extra_idx)
            });
            if let Some(last) = self.clusters.last_mut() {
                last.extend_widths([1], &mut self.extras);
            }
            self.push_text(arena, offset, text);
            self.len += 1;
            return Some(1);
        }
        // A second plain mark after a space: promote the first to a standalone
        // cell so this one has a visible base (the DFA's whole-text rule).
        if !is_selector && last_visible == Some(' ') {
            let line = self.as_str(arena, offset);
            if let Some(last) = self.clusters.last_mut()
                && !last.blank
            {
                let start = line.len().saturating_sub(last.text_len as usize);
                *promoted = last.promote_mark_after_space(
                    &line[start..],
                    &mut self.extras,
                );
            }
            if *promoted {
                self.len += 1;
            }
        }
        let stray_mark =
            last_visible.is_some_and(|b| vtty_width::mark_is_stray(first, b));
        // A plain combining mark attaches to a space base; only selectors treat a
        // trailing space as no base. Only a selector with no base is dropped.
        let space_base = last_visible == Some(' ');
        // No visible base: the empty line, a gap, or a standalone mark
        // (a 0-width mark promoted to its own cell is not a selector base).
        let no_base = last_visible.is_none();
        if stray_mark || (is_selector && (no_base || space_base || last_blank))
        {
            // A direct mark dropped on an empty line past the content
            // materializes the leading gap, so a later lone mark drops.
            if self.clusters.is_empty() && self.start_col > 0 {
                self.blank = true;
            }
            return Some(0);
        }
        None
    }

    /// Move a run's 0-cell ZWJ continuation into the previous cluster, so the
    /// per-flush width cannot split the family into 2-cell glyphs.
    fn rebind_zwj_cont<'a>(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &'a str,
        width: u16,
        widths: Option<&'a [u8]>,
        zwj_open: bool,
        trailing_selector: bool,
    ) -> Option<(&'a str, u16, Option<&'a [u8]>)> {
        if !zwj_open || !trailing_selector || width == 0 {
            return None;
        }
        let first = text.chars().next()?;
        if !vtty_width::is_zwj_target(first) {
            return None;
        }
        let first_len = first.len_utf8();
        // Use the DFA width of the first char (its trailing selectors fold in), not
        // the native width: a `❤ VS16` continuation drops both cells (the 23 B
        // seed-23 over-advance).
        let w = vtty_width::cell_widths(text)
            .first()
            .copied()
            .unwrap_or(0)
            .min(width as usize) as u16;
        let mut buf = [0_u8; 4];
        let encoded = first.encode_utf8(&mut buf);
        self.push_text(arena, offset, encoded);
        if let Some(last) = self.clusters.last_mut() {
            // The continuation is 0 cells; record it, materializing the ASCII
            // prefix first so widths stay char-aligned with `text_len`.
            if !last.has_widths(&self.extras) {
                last.extend_widths(
                    std::iter::repeat_n(1, last.text_len as usize),
                    &mut self.extras,
                );
            }
            last.extend_widths(std::iter::repeat_n(0, 1), &mut self.extras);
        }
        Some((
            &text[first_len..],
            width.saturating_sub(w),
            widths.map(|ws| &ws[1..]),
        ))
    }

    /// Finalize the cell total, recomputing the last cluster when a selector or a
    /// merged family changed the base's width.
    fn account_width(
        &mut self,
        arena: &[u8],
        offset: usize,
        merged: bool,
        width: u16,
        is_selector: bool,
        trailing_selector: bool,
    ) {
        // Only a VS16/VS15 selector may change the base's width; a combining mark
        // or ZWJ must not re-widen a REP-flushed base (the 18 B seed-1). A char
        // merged into a trailing ZWJ still recomputes.
        if (width == 0 && is_selector)
            || (merged && trailing_selector && width > 0)
        {
            // Recompute the last cluster only: the DFA re-joins a fresh base after a
            // control-closed ZWJ and truncates it (the 37 B seed-37). Gap clusters
            // carry no text.
            let last_cells =
                self.clusters.last().map_or(0, |c| c.cell_width as u32);
            let last_text_len =
                self.clusters.last().map_or(0, |c| c.text_len as usize);
            let last_text_start =
                self.range_len().saturating_sub(last_text_len);
            let last_widths: Vec<u8> = vtty_width::cell_widths(
                &self.as_str(arena, offset)[last_text_start..],
            )
            .into_iter()
            .map(|w| w as u8)
            .collect();
            let last_correct: u32 =
                last_widths.iter().map(|&w| w as u32).sum::<u32>();
            if let Some(last) = self.clusters.last_mut() {
                last.set_widths(last_widths, &mut self.extras);
            }
            // `merged` bumped the last cluster's width but not `self.len`: add the
            // bump back before subtracting, or it saturates to 0 (the 78 B
            // REP-family case).
            let correct = self
                .len
                .saturating_add(if merged { width as u32 } else { 0 })
                .saturating_sub(last_cells)
                + last_correct;
            let delta = last_correct as isize - last_cells as isize;
            self.len = correct;
            if delta < 0 {
                // VS15 narrowing: the base loses the cell, not the selector cluster,
                // so walk back past 0-width and blank clusters and shrink the base.
                let mut remaining = delta.unsigned_abs() as u16;
                for c in self.clusters.iter_mut().rev() {
                    if c.blank || c.cell_width == 0 {
                        continue;
                    }
                    let take = remaining.min(c.cell_width);
                    c.cell_width -= take;
                    remaining -= take;
                    if remaining == 0 {
                        break;
                    }
                }
            } else if let Some(last) = self.clusters.last_mut() {
                last.cell_width =
                    (last.cell_width as isize + delta).max(0) as u16;
            }
        } else {
            self.len += width as u32;
        }
    }

    /// Append `n` blank cells as one gap cluster. The raw-LF hot path.
    #[inline]
    pub(crate) fn append_blanks(&mut self, n: usize) {
        // An all-blank line folds the gap into `start_col`: no cluster, no spill.
        // Once content exists the gap is mid-line and stays a blank cluster.
        if self.clusters.is_empty() {
            self.start_col += n as u16;
        } else {
            self.append_blank_cluster(n);
        }
        self.len += n as u32;
    }

    /// Append `n` materialized blank cells (CUF/CHT pad), not folded into
    /// `start_col`; a later mark treats them as a pad.
    pub(crate) fn append_materialized_blanks(&mut self, n: usize) {
        self.append_blank_cluster(n);
        self.len += n as u32;
    }

    /// Merge `n` blank cells into the tail gap cluster, or start one.
    fn append_blank_cluster(&mut self, n: usize) {
        let merged = match self.clusters.last_mut() {
            Some(last) if last.blank => {
                last.cell_width += n as u16;
                true
            }
            _ => false,
        };
        if !merged {
            self.push_cluster(Cluster::blank(n as u16, 0));
        }
    }

    /// Emit one cluster's cells from its per-char widths (stored or derived).
    fn emit_cluster_intrinsic(
        out: &mut Materialized,
        slice: &str,
        base_sid: u16,
        cell_width: u16,
        hyperlink: Option<&Arc<Hyperlink>>,
    ) {
        let mut chars = slice.chars();
        let mut next = chars.next();
        let mut next_w = next.map(|c| vtty_width::cell_width(c).unwrap_or(0));
        let mut emitted = 0_usize;
        while emitted < cell_width as usize {
            let Some(c) = next else { break };
            let w =
                next_w.unwrap_or(0).max(1).min(cell_width as usize - emitted)
                    as u8;
            next = chars.next();
            next_w = next.map(|c| vtty_width::cell_width(c).unwrap_or(0));
            let mut combining = CompactString::default();
            while next_w == Some(0) {
                if let Some(mark) = next {
                    combining.push(mark);
                }
                next = chars.next();
                next_w = next.map(|c| vtty_width::cell_width(c).unwrap_or(0));
            }
            let combining = if combining.is_empty() {
                None
            } else {
                Some(Arc::new(combining))
            };
            let extra_idx = out.alloc_extra(hyperlink.cloned(), combining);
            out.cells.push(Cell::glyph_with_extra(
                c, base_sid, w, false, extra_idx,
            ));
            emitted += w as usize;
        }
    }

    fn emit_cluster_cells(
        out: &mut Materialized,
        slice: &str,
        base_sid: u16,
        widths: &[u8],
        styles: Option<&[u16]>,
        cell_width: u16,
        hyperlink: Option<&Arc<Hyperlink>>,
    ) {
        let mut chars = slice.chars().zip(widths.iter()).peekable();
        let mut emitted = 0_usize;
        let mut char_idx = 0_usize;
        while emitted < cell_width as usize {
            let Some((c, &w0)) = chars.next() else { break };
            let sid = styles
                .and_then(|s| s.get(char_idx).copied())
                .unwrap_or(base_sid);
            char_idx += 1;
            let w =
                (w0 as usize).max(1).min(cell_width as usize - emitted) as u8;
            let mut combining = CompactString::default();
            while let Some(&(next, &nw)) = chars.peek() {
                if nw == 0 {
                    combining.push(next);
                    chars.next();
                    char_idx += 1;
                } else {
                    break;
                }
            }
            let combining = if combining.is_empty() {
                None
            } else {
                Some(Arc::new(combining))
            };
            let extra_idx = out.alloc_extra(hyperlink.cloned(), combining);
            let cell = Cell::glyph_with_extra(c, sid, w, false, extra_idx);
            out.cells.push(cell);
            emitted += w as usize;
        }
    }

    /// Reconstruct the visible cells: the one walk over `clusters` and `text`
    /// that the other read paths derive from.
    pub(crate) fn visible_cells(
        &self,
        arena: &[u8],
        offset: usize,
    ) -> Materialized {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent(
            "visible_cells",
        );
        let mut m = Materialized::new(Vec::with_capacity(self.len as usize));
        // Leading gap: `start_col` blank cells (the implicit column pad).
        for _ in 0..self.start_col {
            m.cells.push(Cell::null());
        }
        let text = self.as_str(arena, offset);
        let mut byte = 0_usize;
        for cluster in &self.clusters {
            if cluster.blank {
                let sid = cluster.style;
                for _ in 0..cluster.cell_width {
                    m.cells.push(Cell::pad(sid, false));
                }
                continue;
            }
            let slice = &text[byte..byte + cluster.text_len as usize];
            // Pure-ASCII cluster: every byte is one 1-cell char.
            if !cluster.non_ascii {
                let extra_idx = match cluster.hyperlink(&self.extras) {
                    None => 0,
                    Some(h) => m.alloc_extra(Some(h.clone()), None),
                };
                let sid = cluster.style;
                m.cells.extend(slice.bytes().map(|b| {
                    Cell::glyph_with_extra(b as char, sid, 1, false, extra_idx)
                }));
                byte += cluster.text_len as usize;
                continue;
            }
            // Non-ASCII cluster: the stored record, or a re-derive when the
            // write path skipped the store.
            if !cluster.has_widths(&self.extras) {
                if !cluster.dfa {
                    Self::emit_cluster_intrinsic(
                        &mut m,
                        slice,
                        cluster.style,
                        cluster.cell_width,
                        cluster.hyperlink(&self.extras),
                    );
                } else {
                    let ws: Vec<u8> = vtty_width::cell_widths(slice)
                        .into_iter()
                        .map(|w| w as u8)
                        .collect();
                    Self::emit_cluster_cells(
                        &mut m,
                        slice,
                        cluster.style,
                        &ws,
                        None,
                        cluster.cell_width,
                        cluster.hyperlink(&self.extras),
                    );
                }
                byte += cluster.text_len as usize;
                continue;
            }
            let widths = cluster.widths(&self.extras);
            let styles = if cluster.has_styles(&self.extras) {
                Some(cluster.styles(&self.extras))
            } else {
                None
            };
            Self::emit_cluster_cells(
                &mut m,
                slice,
                cluster.style,
                widths,
                styles,
                cluster.cell_width,
                cluster.hyperlink(&self.extras),
            );
            byte += cluster.text_len as usize;
        }
        // ED0 on a default pen trims the clusters and keeps the row width (the
        // erased tail is one implicit blank). With no cluster left there is no
        // text to derive cells from, so the width is the row: all default pen.
        if self.clusters.is_empty() {
            m.cells.resize(self.len as usize, Cell::null());
        }
        m
    }

    /// [`Self::visible_cells`] into the caller's scratch buffers, for the grep
    /// pane's per-line-per-frame call.
    pub(crate) fn visible_cells_into(
        &self,
        arena: &[u8],
        offset: usize,
        out: &mut Materialized,
    ) {
        let _span = fastrace::local::LocalSpan::enter_with_local_parent(
            "visible_cells",
        );
        out.cells.clear();
        out.extras = None;
        out.wrapped = false;
        out.dead_len = 0;
        out.blank = false;
        out.cells.reserve(self.len as usize);
        // Leading gap: `start_col` blank cells (the implicit column pad).
        for _ in 0..self.start_col {
            out.cells.push(Cell::null());
        }
        let text = self.as_str(arena, offset);
        let mut byte = 0_usize;
        for cluster in &self.clusters {
            if cluster.blank {
                let sid = cluster.style;
                for _ in 0..cluster.cell_width {
                    out.cells.push(Cell::pad(sid, false));
                }
                continue;
            }
            let slice = &text[byte..byte + cluster.text_len as usize];
            // Pure-ASCII cluster: every byte is one 1-cell char.
            if !cluster.non_ascii {
                let extra_idx = match cluster.hyperlink(&self.extras) {
                    None => 0,
                    Some(h) => out.alloc_extra(Some(h.clone()), None),
                };
                let sid = cluster.style;
                out.cells.extend(slice.bytes().map(|b| {
                    Cell::glyph_with_extra(b as char, sid, 1, false, extra_idx)
                }));
                byte += cluster.text_len as usize;
                continue;
            }
            // Non-ASCII cluster: the stored record, or a re-derive when the
            // write path skipped the store.
            if !cluster.has_widths(&self.extras) {
                if !cluster.dfa {
                    Self::emit_cluster_intrinsic(
                        out,
                        slice,
                        cluster.style,
                        cluster.cell_width,
                        cluster.hyperlink(&self.extras),
                    );
                } else {
                    let ws: Vec<u8> = vtty_width::cell_widths(slice)
                        .into_iter()
                        .map(|w| w as u8)
                        .collect();
                    Self::emit_cluster_cells(
                        out,
                        slice,
                        cluster.style,
                        &ws,
                        None,
                        cluster.cell_width,
                        cluster.hyperlink(&self.extras),
                    );
                }
                byte += cluster.text_len as usize;
                continue;
            }
            let widths = cluster.widths(&self.extras);
            let styles = if cluster.has_styles(&self.extras) {
                Some(cluster.styles(&self.extras))
            } else {
                None
            };
            Self::emit_cluster_cells(
                out,
                slice,
                cluster.style,
                widths,
                styles,
                cluster.cell_width,
                cluster.hyperlink(&self.extras),
            );
            byte += cluster.text_len as usize;
        }
        // Same stripped-row rule as `visible_cells`.
        if self.clusters.is_empty() {
            out.cells.resize(self.len as usize, Cell::null());
        }
    }

    /// Materialize into a cell grid: the one-time switch to the editable shape.
    /// Wide chars re-add their blank continuation.
    pub(crate) fn to_cells(
        &self,
        arena: &[u8],
        offset: usize,
    ) -> Materialized {
        let mut m = self.visible_cells(arena, offset);
        m.dead_len = self.range_len() as u32;
        m.blank = self.blank;
        m = m.with_wide_trailers();
        // Preserve the full cell count: the visible walk elides a trailing gap that
        // `len` counts, so a coercing edit must not shrink the line (the 94 B).
        while m.cells.len() < self.len as usize {
            m.cells.push(Cell::null());
        }
        m
    }
}
