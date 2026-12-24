// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Clustered line storage, contiguous text plus its run and extras tables.

use alloc::vec::Vec;
use core::fmt;
use core::range::Range;

use smallvec::SmallVec;

use super::{NO_EXTRA, Run, RunExtra};

/// The clustered line shape.
///
/// A contiguous-text line, text plus attribute runs measured in cells,
/// append-only while streaming.
#[derive(Clone, PartialEq)]
pub struct ClusteredLine {
    /// The byte range into the screen's shared text arena, logical.
    pub range: Range<usize>,
    /// The attribute runs, inline up to 1.
    pub runs: SmallVec<Run, 1>,
    /// The rare hyperlink, style and widths records, indexed
    /// by `Run::extra_idx`. Empty for the common case.
    pub extras: Vec<RunExtra>,
    /// The leading gap of blank cells, the raw-`LF` pad.
    pub start_col: u16,
    /// The total length measured in cells.
    pub len: u32,
    /// Whether the row is wrapped.
    pub wrapped: bool,
    /// This row's leading gap is a blank, a dropped mark materialized it.
    pub blank: bool,
}

impl fmt::Debug for ClusteredLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            f.debug_struct("ClusteredLine")
                .field("range", &self.range)
                .field("runs", &self.runs)
                .field("extras", &self.extras)
                .field("start_col", &self.start_col)
                .field("len", &self.len)
                .field("wrapped", &self.wrapped)
                .field("blank", &self.blank)
                .finish()
        } else {
            f.debug_struct("ClusteredLine")
                .field("range", &self.range)
                .field("len", &self.len)
                .field("runs", &self.runs.len())
                .field("extras", &self.extras.len())
                .field("start_col", &self.start_col)
                .field("wrapped", &self.wrapped)
                .field("blank", &self.blank)
                .finish_non_exhaustive()
        }
    }
}

impl Default for ClusteredLine {
    /// Returns an empty clustered line, the same value
    /// as [`ClusteredLine::new`].
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl ClusteredLine {
    /// Returns an empty line.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            range: Range { start: 0, end: 0 },
            runs: SmallVec::new(),
            extras: Vec::new(),
            start_col: 0,
            len: 0,
            wrapped: false,
            blank: false,
        }
    }

    /// Returns a full-width blank line: one gap run of `width` cells.
    #[must_use]
    pub fn blank(style: u16, width: usize) -> Self {
        let mut line = Self::new();
        line.push_run(Run::blank(width as u16, style));
        line.len = width as u32;
        line
    }

    /// Returns `true` if the line is already the full-width blank for `style`.
    #[must_use]
    #[inline]
    pub fn is_blank(&self, style: u16, width: usize) -> bool {
        self.shape() == Self::blank_shape(style, width)
    }

    /// Returns the blank shape's key, packed like [`Self::shape`].
    #[inline]
    const fn blank_shape(style: u16, width: usize) -> u64 {
        // `range` is `0..0`, `start_col` 0, `len` = width, no flags, one
        // run of `width` cells with no text, the given style.
        (width as u64) << 32 | ((style as u64) << 8) | (width as u64)
    }

    /// Packs the blank test's state into one key, laid out like
    /// [`Self::blank_shape`].
    #[inline]
    fn shape(&self) -> u64 {
        let (cw, tl, st, blank, extra) = match &self.runs[..] {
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
            || extra != NO_EXTRA as u64
        {
            return u64::MAX;
        }
        (self.len as u64) << 32 | (st << 8) | cw
    }

    /// Resets to a full-width blank in place, reusing the run.
    pub fn reset_to_blank(&mut self, style: u16, width: usize) {
        // Fast exit for the repeated-clear shape: one full-width blank run
        // of the same style. The post-state below is the gate, so skipping is
        // always correct.
        if self.start_col == 0
            && self.len == width as u32
            && !self.wrapped
            && !self.blank
            && self.range.start == 0
            && self.range.end == 0
            && self.runs.len() == 1
            && let Some(c) = self.runs.first()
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
        // Reuse the first run slot as the blank, dropping the rest in place:
        // a `push_run` per row would re-run the reserve check.
        self.runs.truncate(1);
        match self.runs.first_mut() {
            Some(c) => {
                c.cell_width = width as u16;
                c.text_len = 0;
                c.style = style;
                c.blank = true;
                c.non_ascii = false;
                c.dfa = false;
                c.extra_idx = NO_EXTRA;
            }
            None => self.push_run(Run::blank(width as u16, style)),
        }
    }

    /// Pushes a run, growing to 8 on the first spill.
    #[inline]
    pub(super) fn push_run(&mut self, c: Run) {
        if self.runs.len() == self.runs.capacity() {
            let next = (self.runs.capacity() * 2).max(8);
            self.runs.reserve(next - self.runs.len());
        }
        self.runs.push(c);
    }

    /// Does nothing; the scrollback trim reclaims the slack.
    pub const fn freeze(&mut self) {}

    /// Returns `true` if the run vec spilled to the heap, the only state
    /// [`Self::freeze`] could reclaim.
    #[must_use]
    #[inline]
    pub const fn runs_spilled(&self) -> bool {
        self.runs.spilled()
    }

    /// Drops trailing gap runs so `len` reflects the content end.
    pub fn truncate_trailing_blanks(&mut self) {
        // Only default-styled blanks are implicit padding; a styled blank, from
        // `ED`/`EL` or BCE, is erased content, so an append past it overwrites in place.
        while let Some(last) = self.runs.last() {
            if last.blank && last.style == 0 {
                self.len -= last.cell_width as u32;
                self.runs.pop();
            } else {
                break;
            }
        }
    }

    /// Shrinks the single gap run to the cursor column, the `EL 0` erase
    /// on a cleared line.
    ///
    /// Returns `false` when the line is not a single gap run.
    pub fn truncate_to_end_blank(&mut self, x: usize) -> bool {
        if self.runs.len() != 1 || !self.runs[0].blank {
            return false;
        }
        if x >= self.len as usize {
            return true;
        }
        let w = x as u32;
        if w == 0 {
            self.runs.clear();
            self.len = 0;
            self.start_col = 0;
            self.wrapped = false;
            self.blank = false;
        } else {
            self.runs[0].cell_width = w as u16;
            self.len = w;
        }
        true
    }

    /// Trims to `x` cells, the `EL 0` erase when the cut lands on a run
    /// boundary.
    pub fn truncate_to_end(&mut self, x: usize) -> bool {
        if x >= self.len as usize {
            return true;
        }
        let x32 = x as u32;
        // The cut eats the leading gap: no runs survive.
        if x32 <= u32::from(self.start_col) {
            self.runs.clear();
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
        let mut keep = self.runs.len();
        for (i, c) in self.runs.iter().enumerate() {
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
        let dropped: usize = self.runs[keep..].iter().map(|c| c.text_len as usize).sum();
        self.runs.truncate(keep);
        self.range.end -= dropped;
        self.len = x32;
        self.wrapped = false;
        true
    }
}

impl ClusteredLine {
    /// Returns the line text as `&str`.
    ///
    /// # Panics
    ///
    /// Panics if `range` falls outside `arena` or the bytes are not UTF-8,
    /// which a line built through this type cannot produce.
    #[must_use]
    #[inline]
    pub fn as_str<'a>(&self, arena: &'a [u8], offset: usize) -> &'a str {
        let slice = &arena[offset + self.range.start..offset + self.range.end];
        core::str::from_utf8(slice).expect("text arena is always valid UTF-8")
    }

    /// Returns the range len.
    #[must_use]
    pub const fn range_len(&self) -> usize {
        self.range.end.saturating_sub(self.range.start)
    }

    /// Returns `true` if an ASCII append can skip the trailing-blank and ZWJ
    /// prep.
    #[must_use]
    #[inline]
    pub fn tail_clean_for_ascii(&self) -> bool {
        match self.runs.last() {
            None => true,
            Some(last) => !last.blank && !last.non_ascii,
        }
    }

    /// Returns `true` if the last non-blank run ends in an open ZWJ.
    #[must_use]
    pub fn trailing_zwj(&self, arena: &[u8], offset: usize) -> bool {
        let Some(last) = self.runs.last() else {
            return false;
        };
        if last.blank || last.text_len == 0 {
            return false;
        }
        // Pure-ASCII run: every char is a 1-cell ASCII char, so no ZWJ/VS tail:
        // the `non_ascii` flag replaces the first_non_ascii scan.
        if !last.non_ascii {
            return false;
        }
        // A trailing ZWJ/VS is 0-width, so a non-zero last width proves no open
        // joiner and the char scan is skippable. Needs a stored record.
        if last.has_widths(&self.extras) && last.widths(&self.extras).last() != Some(&0) {
            return false;
        }
        let line = self.as_str(arena, offset);
        let start = line.len().saturating_sub(last.text_len as usize);
        let tail = &line[start..];
        // The joiner is open when the tail is a ZWJ plus only 0-width marks: a
        // combining mark continues it, so the next width-consuming non-target
        // breaks it, the 18 B `❤ VS16 REP ́ ZWJ ̣ J`.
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
}
