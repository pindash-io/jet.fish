// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal cell and line storage.
//!
//! A [`Line`] row is either the append-optimized [`ClusteredLine`] shape or the
//! random-access [`Materialized`] cell grid, both built from packed 8-byte
//! [`Cell`]s.
//!
//! # Examples
//!
//! A [`Cell`] is a packed glyph or a pad. A pad is not a base for a mark:
//!
//! ```
//! use jetfish_line::Cell;
//!
//! let pad = Cell::null();
//! let space = Cell::space(0, false);
//! assert!(pad.is_pad());
//! assert!(!space.is_pad());
//! assert_eq!(pad.ch(), ' ');
//! assert_eq!(space.ch(), ' ');
//! ```
//!
//! A [`Line`] row is append-optimized when clustered, and random-access once
//! materialized:
//!
//! ```
//! use jetfish_line::{Cell, Line};
//!
//! let clustered = Line::new();
//! assert!(!clustered.is_cells());
//!
//! let grid = Line::cells(vec![Cell::space(0, false); 3]);
//! assert!(grid.is_cells());
//! assert_eq!(grid.len(), 3);
//! ```
//!
//! # Features
//!
//! - `hotpath`: per-call hotpath instrumentation.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Cell storage packs rows, runs and style ids into fixed-size fields whose range the caller has already bounded"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;
#[cfg(feature = "hotpath")]
extern crate std;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use compact_str::CompactString;
use jetfish_protocol::{Hyperlink, new_hasher};
use jetfish_style::Attrs;

mod cell;
mod cell_extra;
pub mod clustered;
mod line;
mod materialized;
mod ops;
mod query;
mod style_set;
mod text;
mod write;

pub use cell::Cell;
use cell::NO_EXTRA;
pub use cell_extra::CellExtra;
pub use clustered::ClusteredLine;
pub use line::Line;
use materialized::MarkAttach;
pub use materialized::{GlyphSpec, Materialized};
pub use ops::{
    clear_wide_cells, collect_combining, erase_full, first_cell_width, is_selector, is_vs_selector,
    is_wide_lead, is_wide_trailer, prefix_fitting_from_widths,
};
use ops::{cont_lead, is_mark_base};
pub use style_set::StyleSet;
pub use write::CellWrite;

/// The packed struct sizes, enforced at compile time.
const _: () = {
    assert!(size_of::<Cell>() == 8, "Cell must stay 8 bytes");
    assert!(size_of::<CellExtra>() == 24, "CellExtra must stay 24 bytes");
    assert!(size_of::<clustered::Run>() == 16, "Run must stay 16 bytes");
    assert!(size_of::<clustered::RunExtra>() == 64, "RunExtra must stay 64 bytes");
    assert!(size_of::<ClusteredLine>() == 72, "ClusteredLine must stay 72 bytes");
    assert!(size_of::<Materialized>() == 56, "Materialized must stay 56 bytes");
    assert!(size_of::<Line>() == 72, "Line must stay 72 bytes");
};

#[cfg(test)]
mod visible_tests {
    use alloc::vec;

    use super::*;

    /// Layout scratch-buffer path must materialize the same cells as
    /// the allocating `visible_cells` path.
    #[test]
    fn visible_cells_into_matches_visible_cells() {
        let line = Line::cells(vec![Cell::space(0, false), Cell::space(1, false), Cell::null()]);
        let mut out = Materialized::default();
        line.visible_cells_into(b"", 0, &mut out);
        let expected = line.visible_cells(b"", 0);
        assert_eq!(out.cells, expected.cells);
        assert_eq!(out.extras, expected.extras);
    }
}

#[cfg(test)]
mod clustered_combining_tests {
    use alloc::sync::Arc;
    use alloc::vec::Vec;

    use compact_str::CompactString;

    use crate::{CellWrite, ClusteredLine, Line, StyleSet};

    #[test]
    fn set_cell_keeps_a_combining_mark_on_a_clustered_line() {
        let mut line = Line::new();
        let mut arena: Vec<u8> = Vec::new();
        let mut styles = StyleSet::new();
        let combining: Option<Arc<CompactString>> = Some(Arc::new("\u{17D2}".into()));
        let (_, _) = line.set_cell(
            &mut arena,
            0,
            &mut styles,
            CellWrite {
                x: 0,
                ch: 'ខ',
                combining,
                width: 1,
                attrs: jetfish_style::Attrs::DEFAULT,
                hyperlink: None,
                protected: false,
                prefer_before: false,
            },
        );
        let cells = line.visible_cells(&arena, 0);
        assert!(
            cells.combining(0).unwrap_or("").contains('\u{17D2}'),
            "the coeng must stay attached to its base cell"
        );
    }

    #[test]
    fn rebind_zwj_cont_materializes_a_non_ascii_prefix() {
        let mut cl = ClusteredLine::new();
        let mut arena: Vec<u8> = Vec::new();
        // A heart + open ZWJ in one append skips the run's width store; the
        // next ZWJ target must re-materialize that prefix per-char, not per-byte.
        cl.append_run(&mut arena, 0, "\u{2764}\u{200D}", 2, 0, None, None, false, true);
        cl.append_run(&mut arena, 0, "\u{1F469}", 2, 0, None, None, true, false);
        let cells = cl.visible_cells(&arena, 0);
        // The family stays one 2-cell glyph; the ZWJ and the target fold into it.
        assert_eq!(cells.len(), 1, "the ZWJ family must stay one cell");
        assert_eq!(cells[0].width(), 2, "the heart keeps its 2-cell emoji width");
        assert_eq!(cells[0].ch(), '\u{2764}');
        let cm = cells.combining(0).unwrap_or("");
        assert!(cm.contains('\u{200D}'), "the ZWJ folds into the base");
        assert!(cm.contains('\u{1F469}'), "the target folds into the base");
    }
}

#[cfg(test)]
mod blank_tests {
    use super::*;

    /// `is_blank` must recognize the canonical blank shape; the erase path's
    /// skip relies on it.
    #[test]
    fn is_blank_matches_the_canonical_blank_shape() {
        let line = Line::blank_with_style(0, 80);
        assert!(line.is_blank(0, 80), "the blank line must be recognized");
        assert!(!line.is_blank(1, 80), "a different style is not blank");
        assert!(!line.is_blank(0, 81), "a different width is not blank");
        // A blank with a non-zero style is recognized for that style only.
        let styled = Line::blank_with_style(7, 80);
        assert!(styled.is_blank(7, 80));
        assert!(!styled.is_blank(0, 80));
    }
}

#[cfg(test)]
mod batched_ascii_differential_tests {
    use alloc::vec;

    use jetfish_style::Attrs;

    use super::*;

    /// Builds a 10-cell line with a wide glyph at `col`.
    fn line_with_wide(col: usize) -> Line {
        let mut cells = vec![Cell::space(0, false); 10];
        cells[col] = Cell::glyph_with_extra('界', 3, 2, false, u16::MAX);
        cells[col + 1] = Cell::pad(0, false);
        Line::cells(cells)
    }

    /// `set_ascii_cells` matches the per-char loop it replaces, for every
    /// wide-glyph placement and write range.
    #[test]
    fn set_ascii_cells_matches_per_char_writes() {
        let attrs = Attrs::DEFAULT;
        for wide_col in 0_usize..8 {
            for x in 0_usize..10 {
                for n in 1_usize..=5 {
                    if x + n > 10 {
                        continue;
                    }
                    let mut batched = line_with_wide(wide_col);
                    let mut per_char = batched.clone();
                    let mut styles_a = StyleSet::new();
                    let mut styles_b = StyleSet::new();
                    let bytes: Vec<u8> = (0..n).map(|i| b'a' + i as u8).collect();
                    batched.set_ascii_cells(b"", 0, &mut styles_a, x, &bytes, attrs, None, false);
                    for (i, &b) in bytes.iter().enumerate() {
                        per_char.set_ascii_cell(
                            b"",
                            0,
                            &mut styles_b,
                            x + i,
                            b,
                            attrs,
                            None,
                            false,
                        );
                    }
                    let Line::Cells(a) = &batched else { unreachable!() };
                    let Line::Cells(b) = &per_char else { unreachable!() };
                    assert_eq!(
                        a.cells, b.cells,
                        "batched != per-char: wide_col={wide_col} x={x} n={n}"
                    );
                    assert_eq!(
                        a.extras, b.extras,
                        "extras differ: wide_col={wide_col} x={x} n={n}"
                    );
                }
            }
        }
    }

    /// `erase_full` matches the full-range wide scan it replaces, for every
    /// wide-glyph position around the erased range.
    #[test]
    fn erase_full_matches_full_range_scan() {
        for wide_col in 0_usize..9 {
            for start in 0_usize..10 {
                for end in start..=10_usize {
                    let mut new = line_with_wide(wide_col);
                    let mut old = new.clone();
                    let Line::Cells(new_cells) = &mut new else { unreachable!() };
                    let Line::Cells(old_cells) = &mut old else { unreachable!() };
                    let blank = Cell::space(5, false);
                    erase_full(new_cells, start, end, false, blank);
                    // Reference: the previous full-range scan implementation.
                    old_cells.extend_nulls(end);
                    let no_wide = (start == 0 || old_cells.cells[start - 1].width() <= 1)
                        && old_cells.cells[start..end].iter().all(|c| c.width() <= 1);
                    if no_wide {
                        old_cells.cells[start..end].fill(blank);
                    } else {
                        for i in start..end {
                            clear_wide_cells(&mut old_cells.cells, i, blank);
                            old_cells.cells[i] = blank;
                        }
                    }
                    assert_eq!(
                        new_cells.cells, old_cells.cells,
                        "erase_full != full scan: wide_col={wide_col} start={start} end={end}"
                    );
                }
            }
        }
    }
}
