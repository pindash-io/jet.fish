// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `SGR` color spans and span-style lookups.

use alloc::vec::Vec;
use core::range::Range;

use jetfish_style::Style;
use vtty::{ColorId, SgrFlags, StyleFlags, UnderlineStyle};

use crate::new_hasher;

/// A styled byte range over `state.text`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// The half-open byte range into `state.text` (`&text[span.range]`).
    pub range: Range<usize>,
    /// The raw `SGR` style (fg / bg / flags / underline style + color).
    pub style: Style,
}

impl Span {
    /// Constructs a [`Span`].
    #[must_use]
    pub const fn new(range: Range<usize>, style: Style) -> Self {
        Self { range, style }
    }

    /// Returns `true` if `index` falls inside this span's `[start, end)` range.
    #[inline]
    #[must_use]
    pub fn contains(&self, index: usize) -> bool {
        self.range.contains(&index)
    }

    /// Returns the effective foreground.
    ///
    /// `SGR 5` blink paints the background while the blink phase is off.
    /// `blink` is the caller's phase, so this stays `const` and pure.
    #[inline]
    #[must_use]
    pub const fn effective_fg(&self, blink: bool) -> ColorId {
        if !blink && self.style.flags.contains(SgrFlags::BLINK) {
            self.style.bg
        } else {
            self.style.fg
        }
    }
}

/// A sorted `SGR` color spans list with byte-index lookups
/// (`Vec<Span>` wrapper).
///
/// # Examples
///
/// ```
/// use jetfish_protocol::Spans;
///
/// let spans = Spans::new();
/// assert!(spans.span_at(0).is_none());
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spans(Vec<Span>);

impl Spans {
    /// Creates a fresh empty span list.
    #[must_use]
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Returns the span covering `index`, or `None` in a gap.
    #[inline]
    #[must_use]
    pub fn span_at(&self, index: usize) -> Option<&Span> {
        // The covering span (if any) is the last one starting at or before
        // `index`.
        let idx = self.partition_point(|sp| sp.range.start <= index);
        let sp = self.get(idx.checked_sub(1)?)?;
        sp.contains(index).then_some(sp)
    }

    /// Returns the background palette id at `index`.
    #[must_use]
    #[inline]
    pub fn bg_at(&self, index: usize, default_bg: ColorId) -> ColorId {
        self.span_at(index).map_or(default_bg, |sp| sp.style.bg)
    }

    /// Returns the foreground palette id + decoration flags at `index`.
    ///
    /// `blink` is the caller's `SGR`-5 blink phase (kept pure here).
    #[must_use]
    #[inline]
    pub fn style_at(
        &self,
        index: usize,
        default_fg: ColorId,
        blink: bool,
    ) -> (ColorId, StyleFlags) {
        match self.span_at(index) {
            Some(sp) => (sp.effective_fg(blink), sp.style.flags.decorations()),
            None => (default_fg, StyleFlags::empty()),
        }
    }

    /// Returns the full `SgrFlags` at `index` (including inverse/blink,
    /// which [`Spans::style_at`] drops).
    #[must_use]
    #[inline]
    pub fn flags_at(&self, index: usize) -> SgrFlags {
        self.span_at(index).map_or(SgrFlags::DEFAULT, |sp| sp.style.flags)
    }

    /// Returns the underline style + color id at `index`.
    ///
    /// The color is `None` for the default underline color.
    #[must_use]
    #[inline]
    pub fn underline_at(&self, index: usize) -> (UnderlineStyle, Option<ColorId>) {
        self.span_at(index).map_or((UnderlineStyle::None, None), |sp| {
            (sp.style.underline_style, sp.style.underline_color)
        })
    }

    /// Returns the spans overlapping `[start, end)`.
    ///
    /// A binary-searched window over the sorted spans.
    #[inline]
    pub fn overlapping(&self, start: usize, end: usize) -> impl Iterator<Item = &Span> {
        let first = self.partition_point(|sp| sp.range.end <= start);
        self[first..].iter().take_while(move |sp| sp.range.start < end)
    }

    /// Hashes the overlapping spans, so a color/style-only change is detected.
    #[must_use]
    pub fn hash_for_range(&self, start: usize, end: usize) -> u64 {
        use core::hash::{Hash, Hasher};
        let mut h = new_hasher();
        for sp in self.overlapping(start, end) {
            sp.range.start.hash(&mut h);
            sp.range.end.hash(&mut h);
            sp.style.fg.hash(&mut h);
            sp.style.bg.hash(&mut h);
            sp.style.flags.bits().hash(&mut h);
            sp.style.underline_style.hash(&mut h);
            sp.style.underline_color.hash(&mut h);
        }
        h.finish()
    }

    /// Hashes only the shaping-relevant properties (boundaries + bold/italic/
    /// dim), so a color-only change reuses the shaped layout.
    #[must_use]
    pub fn shape_hash_for_range(&self, start: usize, end: usize) -> u64 {
        use core::hash::{Hash, Hasher};
        let mut h = new_hasher();
        for sp in self.overlapping(start, end) {
            sp.range.start.hash(&mut h);
            sp.range.end.hash(&mut h);
            sp.style.flags.contains(SgrFlags::BOLD).hash(&mut h);
            sp.style.flags.contains(SgrFlags::ITALIC).hash(&mut h);
            sp.style.flags.contains(SgrFlags::FAINT).hash(&mut h);
        }
        h.finish()
    }
}

impl From<Vec<Span>> for Spans {
    #[inline]
    fn from(spans: Vec<Span>) -> Self {
        Self(spans)
    }
}

impl PartialEq<Vec<Span>> for Spans {
    #[inline]
    fn eq(&self, other: &Vec<Span>) -> bool {
        &self.0 == other
    }
}

impl PartialEq<Spans> for Vec<Span> {
    #[inline]
    fn eq(&self, other: &Spans) -> bool {
        self == &other.0
    }
}

impl<'a> IntoIterator for &'a Spans {
    type Item = &'a Span;
    type IntoIter = core::slice::Iter<'a, Span>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a mut Spans {
    type Item = &'a mut Span;
    type IntoIter = core::slice::IterMut<'a, Span>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter_mut()
    }
}

impl core::ops::Deref for Spans {
    type Target = Vec<Span>;

    #[inline]
    fn deref(&self) -> &Vec<Span> {
        &self.0
    }
}

impl core::ops::DerefMut for Spans {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<Span> {
        &mut self.0
    }
}
