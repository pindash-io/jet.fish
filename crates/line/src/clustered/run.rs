// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Run storage, one grapheme run's ranges, width and extras index.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::hash::{Hash, Hasher};

use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;
use log::trace;
use smallvec::SmallVec;

use super::{NO_EXTRA, RunExtra};

/// A text run in a [`ClusteredLine`](super::ClusteredLine).
///
/// A run of cells sharing a style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    /// The cells this run occupies.
    pub cell_width: u16,
    /// The bytes of this run's text in the shared buffer, 0 for a gap.
    pub text_len: u32,
    /// The interned style id, 0 is blank, not the raw 8-byte `Attrs`.
    pub style: u16,
    /// The gap of `cell_width` blank cells.
    pub blank: bool,
    /// Whether the text holds a non-ASCII byte.
    pub non_ascii: bool,
    /// Whether the DFA width differs from the single-char width.
    pub dfa: bool,
    /// The index into `extras`, or [`NO_EXTRA`].
    pub(super) extra_idx: u32,
}

impl Run {
    /// Returns a gap of `cell_width` blank cells.
    #[must_use]
    #[inline]
    pub const fn blank(cell_width: u16, style: u16) -> Self {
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

    /// Returns a text run.
    ///
    /// `text_len` bytes over `cell_width` cells, no emoji folding.
    #[must_use]
    #[inline]
    pub const fn text(cell_width: u16, text_len: u32, style: u16, extra_idx: u32) -> Self {
        Self { cell_width, text_len, style, blank: false, non_ascii: false, dfa: false, extra_idx }
    }

    /// Returns the run's extras record, or `None` when it has none.
    #[inline]
    fn extra(self, extras: &[RunExtra]) -> Option<&RunExtra> {
        extras.get(self.extra_idx as usize)
    }

    /// Returns the run's mutable extras record, or `None` when it has none.
    #[inline]
    fn extra_mut(self, extras: &mut [RunExtra]) -> Option<&mut RunExtra> {
        extras.get_mut(self.extra_idx as usize)
    }

    /// Returns the run's `OSC 8` hyperlink, if any.
    #[must_use]
    #[inline]
    pub fn hyperlink(self, extras: &[RunExtra]) -> Option<&Arc<Hyperlink>> {
        self.extra(extras).and_then(|e| e.hyperlink.as_ref())
    }

    /// Hashes the run's rendering inputs into `h`: the cell width, the resolved
    /// attrs, the gap/blank distinction and the hyperlink. The interned ids
    /// (`style`, `extra_idx`) are not content.
    pub(crate) fn hash_into(self, h: &mut impl Hasher, styles: &[Attrs], extras: &[RunExtra]) {
        self.cell_width.hash(h);
        styles.get(self.style as usize).copied().unwrap_or(Attrs::DEFAULT).hash(h);
        self.blank.hash(h);
        if let Some(link) = self.hyperlink(extras) {
            link.uri.hash(h);
        }
    }

    /// Returns `true` if a per-char widths record exists.
    #[must_use]
    #[inline]
    pub fn has_widths(self, extras: &[RunExtra]) -> bool {
        self.extra(extras).is_some_and(|e| e.widths.is_some())
    }

    /// Allocates, or reuses this run's side-table slot.
    #[inline]
    pub(super) fn ensure_extra(&mut self, extras: &mut Vec<RunExtra>) {
        if self.extra_idx != NO_EXTRA {
            return;
        }
        extras.push(RunExtra { hyperlink: None, styles: None, widths: None });
        self.extra_idx = (extras.len() - 1) as u32;
    }

    /// Returns `true` if a per-char style record exists.
    #[must_use]
    #[inline]
    pub fn has_styles(self, extras: &[RunExtra]) -> bool {
        self.extra(extras).is_some_and(|e| e.styles.is_some())
    }

    /// Returns the per-char style ids, if recorded.
    #[must_use]
    #[inline]
    pub fn styles(self, extras: &[RunExtra]) -> &[u16] {
        self.extra(extras).and_then(|e| e.styles.as_deref()).unwrap_or(&[])
    }

    /// Records a 0-width mark's own style.
    pub(super) fn record_mark_style(
        &mut self,
        prefix_chars: usize,
        mark_style: u16,
        extras: &mut Vec<RunExtra>,
    ) {
        self.ensure_extra(extras);
        let Some(extra) = self.extra_mut(extras) else { return };
        let styles = extra.styles.get_or_insert_with(Vec::new);
        while styles.len() < prefix_chars {
            styles.push(self.style);
        }
        styles.push(mark_style);
        trace!(target: "mark_style",
            "self.style={} mark_style={mark_style} prefix_chars={prefix_chars} -> {:?}",
            self.style,
            styles
        );
    }

    /// Returns the per-char widths for emoji-folded runs, or `&[]`
    /// when the run is uniform.
    #[must_use]
    #[inline]
    pub fn widths(self, extras: &[RunExtra]) -> &[u8] {
        self.extra(extras).and_then(|e| e.widths.as_deref()).unwrap_or(&[])
    }

    /// Overwrites the per-char widths.
    pub(super) fn set_widths(&mut self, widths: Vec<u8>, extras: &mut Vec<RunExtra>) {
        self.ensure_extra(extras);
        if let Some(extra) = self.extra_mut(extras) {
            extra.widths = Some(SmallVec::from(widths));
        }
    }

    /// Appends per-char widths. An empty record stays `None`.
    #[inline]
    pub(super) fn extend_widths(
        &mut self,
        iter: impl IntoIterator<Item = u8>,
        extras: &mut Vec<RunExtra>,
    ) {
        self.ensure_extra(extras);
        if let Some(extra) = self.extra_mut(extras) {
            extra.widths.get_or_insert_with(SmallVec::new).extend(iter);
        }
    }

    /// Promotes the last width-0 mark to a 1-cell glyph when a space precedes
    /// it. Returns `true` if it happened.
    pub(super) fn promote_mark_after_space(&mut self, tail: &str, extras: &mut [RunExtra]) -> bool {
        let Some(widths) = self.extra_mut(extras).and_then(|e| e.widths.as_mut()) else {
            return false;
        };
        // The space is the second-to-last char (`len` == char count), and the
        // last width is the mark's 0.
        if widths.len() < 2 || tail.chars().nth_back(1) != Some(' ') {
            return false;
        }
        let Some(last) = widths.last_mut() else { return false };
        if *last != 0 {
            return false;
        }
        *last = 1;
        self.cell_width += 1;
        true
    }
}
