// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Page-based scrollback caching with per-line layouts. Each [`Page`] holds a
//! fixed number of lines; each [`Line`] owns its own layout, so a changed row
//! re-lays out only that line. Retention is distance-bounded (never LRU, which
//! dropped layouts mid-scroll).

use core::range::Range;

use indexmap::IndexMap;

use crate::line::Line;

/// How many pages of scrollback are retained on each side of the viewport;
/// farther pages are dropped and re-fetched on scroll-back.
const EVICT_MARGIN_PAGES: usize = 4;

/// A fixed-size slice of terminal history.
pub struct Page {
    /// Absolute index of the first line in this page (0 = oldest line).
    pub first_line: usize,
    /// Number of lines in this page (the last page may be shorter).
    pub line_count: usize,
    /// Per-line caches, parallel to the page's lines.
    pub lines: Vec<Line>,
}

impl Page {
    /// Page index in units of [`PageList::capacity`].
    #[inline]
    #[must_use]
    pub fn page_index(&self, capacity: usize) -> usize {
        self.first_line / capacity.max(1)
    }

    /// Absolute line index one past the last line of this page.
    pub const fn end_line(&self) -> usize {
        self.first_line + self.line_count
    }
}

/// An ordered map of [`Page`]s keyed by page index, bounded to the viewport
/// plus `EVICT_MARGIN_PAGES` on each side by [`PageList::seek`].
pub struct PageList {
    pages: IndexMap<usize, Page>,
    /// Lines per page.
    capacity: usize,
}

impl PageList {
    #[inline]
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self { pages: IndexMap::new(), capacity: capacity.max(1) }
    }

    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Resize the page capacity (viewport rows). Changing the capacity
    /// invalidates every page boundary, so the list is cleared: the caller
    /// re-fetches around the new viewport on the next `seek`.
    pub fn set_capacity(&mut self, capacity: usize) {
        let capacity = capacity.max(1);
        if capacity != self.capacity {
            self.capacity = capacity;
            self.clear();
        }
    }

    /// Oldest cached page by line number.
    #[inline]
    pub fn front(&self) -> Option<&Page> {
        self.iter().next()
    }

    /// Newest cached page by line number.
    #[inline]
    pub fn back(&self) -> Option<&Page> {
        self.iter().next_back()
    }

    /// Iterate pages in ascending line order. `IndexMap` preserves insertion
    /// order (not line order), so sort by `first_line` for a stable
    /// top-to-bottom traversal.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Page> {
        let mut pages: Vec<&Page> = self.pages.values().collect();
        pages.sort_by_key(|page| page.first_line);
        pages.into_iter()
    }

    /// Iterate pages mutably in ascending line order.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Page> {
        let mut pages: Vec<&mut Page> = self.pages.values_mut().collect();
        pages.sort_by_key(|page| page.first_line);
        pages.into_iter()
    }

    /// Drop every page.
    pub fn clear(&mut self) {
        self.pages.clear();
    }

    /// The number of lines in page `idx` for a `total_lines`-line history.
    #[inline]
    fn page_line_count(&self, idx: usize, total_lines: usize) -> usize {
        (idx * self.capacity + self.capacity).min(total_lines)
            - idx * self.capacity
    }

    /// Ensure the page(s) intersecting `visible` are present: fetch missing
    /// viewport pages (plus one prefetch page each side), drop pages farther
    /// than `EVICT_MARGIN_PAGES` (scrolling back re-fetches). Returns the
    /// created page indices (so callers build the matching line layouts).
    #[must_use]
    pub fn seek<F>(
        &mut self,
        visible: Range<usize>,
        total_lines: usize,
        mut fetch: F,
    ) -> Vec<usize>
    where
        F: FnMut(Range<usize>) -> Vec<Line>,
    {
        let (view_start, view_end) = (visible.start, visible.end);
        let capacity = self.capacity;
        let total_pages = total_lines.div_ceil(capacity);
        let mut created = Vec::new();

        if total_pages == 0 {
            self.clear();
            return created;
        }

        let first_needed = (view_start / capacity).min(total_pages - 1);
        let last_needed =
            ((view_end.saturating_sub(1)) / capacity).min(total_pages - 1);

        // Prefetch one page on each side so scrolling into an adjacent page
        // is a cache hit instead of a fetch + layout rebuild.
        let first = first_needed.saturating_sub(1);
        let last = (last_needed + 1).min(total_pages - 1);

        for idx in first..=last {
            // A page's line count is frozen at fetch time; a growing buffer
            // (shell 2 lines → nvim 25) makes it stale: re-fetch or nvim never
            // fits the viewport.
            let expected = self.page_line_count(idx, total_lines);
            if self.pages.get(&idx).is_some_and(|p| p.line_count != expected) {
                self.pages.shift_remove(&idx);
            }
            if !self.pages.contains_key(&idx) {
                let first_line = idx * capacity;
                let end_line = (first_line + capacity).min(total_lines);
                let lines = fetch(Range { start: first_line, end: end_line });
                self.pages.insert(
                    idx,
                    Page { first_line, line_count: lines.len(), lines },
                );
                created.push(idx);
            }
        }

        // Drop pages far from the viewport (text + layout) so the cache stays
        // bounded to viewport + margin, not the whole scrollback: scrolling
        // back re-fetches dropped text. Distance-based (never LRU): a near
        // page is never dropped mid-scroll.
        let keep_from = first.saturating_sub(EVICT_MARGIN_PAGES);
        let keep_to = last.saturating_add(EVICT_MARGIN_PAGES);
        let drop: Vec<usize> = self
            .pages
            .keys()
            .copied()
            .filter(|&idx| idx < keep_from || idx > keep_to)
            .collect();
        for idx in drop {
            self.pages.shift_remove(&idx);
        }

        created
    }
}

#[cfg(test)]
#[path = "../tests/pages/mod.rs"]
mod tests;
