// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Archive and in-memory line fetching.

use core::range::Range;

use crate::line::Line;

fn mem_line_info(
    mem_text: &str,
    abs: usize,
    db_count: i64,
    line_ranges: &[Range<usize>],
) -> (String, usize) {
    let mem_line = abs - db_count as usize;
    let ls = line_ranges.get(mem_line).map_or(mem_text.len(), |r| r.start);
    let le = line_ranges.get(mem_line).map_or(mem_text.len(), |r| r.end);
    (mem_text[ls..le].trim_end_matches('\n').to_string(), ls)
}

/// Fetch the lines in `[start, end)` from the archive (via `fetch`) and the
/// in-memory text, returning page [`crate::line::Line`] records with the
/// state-byte mapping.
pub fn fetch_lines_range<'a, F: FnMut(i64, i64) -> Vec<String>>(
    mut fetch: F,
    mem_text: &'a str,
    db_line_count: i64,
    range: Range<usize>,
    line_ranges: &'a [Range<usize>],
) -> impl Iterator<Item = Line> + 'a {
    let (start, end) = (range.start, range.end);

    // One range query for the archived portion.
    let db_start = start.min(db_line_count as usize);
    let db_end = end.min(db_line_count as usize);
    let db_lines = if db_start < db_end {
        fetch(db_start as i64, db_end as i64)
    } else {
        Vec::new()
    };
    let mut db_iter = db_lines.into_iter();

    (start..end).map(move |abs_line| {
        let (text, state_byte) = if (abs_line as i64) < db_line_count {
            (db_iter.next().unwrap_or_default(), usize::MAX)
        } else {
            let (text, state_byte) =
                mem_line_info(mem_text, abs_line, db_line_count, line_ranges);
            (text, state_byte)
        };
        Line::new(text, state_byte)
    })
}

/// Text of the line at absolute line index `abs` (0-based from the top of the
/// combined archive + in-memory history), for selection extraction.
#[must_use]
pub fn line_text_abs<F: FnMut(i64, i64) -> Vec<String>>(
    mut fetch: F,
    mem_text: &str,
    abs: usize,
    db_count: i64,
    line_ranges: &[Range<usize>],
) -> String {
    if (abs as i64) < db_count {
        return fetch(abs as i64, abs as i64 + 1)
            .into_iter()
            .next()
            .unwrap_or_default();
    }
    mem_line_info(mem_text, abs, db_count, line_ranges).0
}
