// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use parley::Layout;

use jetfish_text::Primitive;

use super::*;

fn lines(range: Range<usize>) -> Vec<Line> {
    range
        .into_iter()
        .map(|i| Line {
            text: format!("line{i}"),
            layout_text: String::new(),
            state_byte: 0,
            spans_hash: 0,
            layout: None,
            glyphs: None,
            glyphs_missing: false,
            cell_bgs: None,
        })
        .collect()
}

fn page_indices(list: &PageList) -> Vec<usize> {
    list.iter().map(|p| p.page_index(list.capacity())).collect()
}

#[test]
fn empty_history_seeks_to_empty() {
    let mut list = PageList::new(25);
    let created =
        list.seek(Range { start: 0, end: 25 }, 0, |_| unreachable!());
    assert!(created.is_empty());
    assert!(list.is_empty());
}

#[test]
fn seek_prefetches_adjacent_pages() {
    let mut list = PageList::new(25);
    // 1000 lines, showing the bottom 25 → viewport page 39.
    // Prefetch one page on each side: [38, 39].
    let created = list.seek(Range { start: 975, end: 1000 }, 1000, lines);
    assert_eq!(created, vec![38, 39]);
    assert_eq!(page_indices(&list), vec![38, 39]);
}

#[test]
fn seek_reuses_cached_pages() {
    let mut list = PageList::new(25);
    let _ = list.seek(Range { start: 975, end: 1000 }, 1000, lines);
    let created = list.seek(Range { start: 976, end: 1000 }, 1000, |_| {
        panic!("should not fetch")
    });
    assert!(created.is_empty());
    assert_eq!(page_indices(&list), vec![38, 39]);
}

#[test]
fn near_pages_stay_resident() {
    let mut list = PageList::new(25);
    let _ = list.seek(Range { start: 975, end: 1000 }, 1000, lines); // [38, 39]
    assert_eq!(page_indices(&list), vec![38, 39]);

    // Jump a few pages up: viewport 36, prefetch [35, 37] → pages 38/39
    // are within the margin and stay resident (no drop mid-scroll).
    let _ = list.seek(Range { start: 900, end: 925 }, 1000, lines);
    assert_eq!(page_indices(&list), vec![35, 36, 37, 38, 39]);
}

#[test]
fn far_pages_are_dropped() {
    let mut list = PageList::new(25);
    let _ = list.seek(Range { start: 975, end: 1000 }, 1000, lines); // [38, 39]
    assert_eq!(page_indices(&list), vec![38, 39]);

    // Jump far up: viewport 0, prefetch [0, 1] → pages 38/39 are beyond
    // the margin and dropped (bounded retention).
    let _ = list.seek(Range { start: 0, end: 25 }, 1000, lines);
    assert_eq!(page_indices(&list), vec![0, 1]);
}

#[test]
fn insufficient_pages_are_kept() {
    let mut list = PageList::new(25);
    let _ = list.seek(Range { start: 25, end: 50 }, 50, lines); // viewport 1, prefetch [0, 1]
    let _ = list.seek(Range { start: 0, end: 25 }, 50, lines); // viewport 0, prefetch [0, 1]
    // Only 2 pages of history; nothing to evict.
    assert_eq!(page_indices(&list), vec![0, 1]);
}

#[test]
fn seek_refetches_page_when_total_grows() {
    let mut list = PageList::new(25);
    // Shell: 2 lines, page 0 has 2 lines.
    let _ = list.seek(Range { start: 0, end: 2 }, 2, lines);
    assert_eq!(list.front().unwrap().line_count, 2);
    // nvim: 25 lines, page 0 must be re-fetched with 25 lines.
    let created = list.seek(Range { start: 0, end: 25 }, 25, lines);
    assert_eq!(created, vec![0]);
    assert_eq!(list.front().unwrap().line_count, 25);
}

#[test]
fn last_page_is_shorter() {
    let mut list = PageList::new(25);
    let _ = list.seek(Range { start: 30, end: 40 }, 40, lines);
    // 40 lines = 2 pages: page 0 (25 lines) and page 1 (15 lines).
    assert_eq!(page_indices(&list), vec![0, 1]);
    assert_eq!(list.front().unwrap().line_count, 25);
    assert_eq!(list.back().unwrap().line_count, 15);
}

#[test]
fn set_capacity_clears_stale_pages() {
    let mut list = PageList::new(25);
    let _ = list.seek(Range { start: 975, end: 1000 }, 1000, lines);
    assert_eq!(list.len(), 2);
    // Shrink the viewport: every page boundary changes, so the cached
    // pages are stale and must be dropped.
    list.set_capacity(2);
    assert_eq!(list.capacity(), 2);
    assert!(list.is_empty());
    // Same capacity is a no-op (keeps cached layouts).
    let _ = list.seek(Range { start: 0, end: 2 }, 1000, lines);
    assert_eq!(list.len(), 2);
    list.set_capacity(2);
    assert_eq!(list.len(), 2);
}

#[test]
fn seek_evicts_far_pages_keeps_near_ones() {
    let mut list = PageList::new(25);
    // Viewport at page 0..2 (with one-page prefetch → 0..3).
    let _ = list.seek(Range { start: 0, end: 50 }, 1000, lines);
    // Build a fake layout + glyphs for every fetched line.
    for page in list.iter_mut() {
        for line in &mut page.lines {
            line.layout = Some(Layout::default());
            line.glyphs =
                Some(vec![
                    Primitive::solid(0.0, 0.0, 8.0, 16.0, 0xFFFF_FFFF);
                    2
                ]);
        }
    }
    assert_eq!(list.len(), 3, "viewport + prefetch pages");

    // Scroll far away: the old pages (0..3) are now > 4 pages behind the
    // new viewport and must be evicted (text kept, layout/glyphs dropped).
    let _ = list.seek(Range { start: 975, end: 1000 }, 1000, lines);
    for page in list.iter() {
        for line in &page.lines {
            if page.first_line < 900 {
                assert!(line.layout.is_none(), "far page layout evicted");
                assert!(line.glyphs.is_none(), "far page glyphs evicted");
                assert!(!line.text.is_empty(), "text kept for re-layout");
            }
        }
    }
}
