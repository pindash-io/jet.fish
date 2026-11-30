// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;
use crate::line::clustered::{Cluster, ClusterExtra};

/// Lock the packed struct sizes: every one of these was hand-shrunk
/// (8-byte packed `Cell`, niche-`Option` extras, inline `Vec` intern
/// tables).
///
/// `ClusterExtra` is 64 rather than 56 because the per-char widths record is a
/// plain `SmallVec<u8, 8>` (32 B) instead of a hand-rolled 24 B inline enum.
/// The struct exists only for clusters that carry a hyperlink or widths, so the
/// 8 B buys 46 fewer lines.
#[test]
fn line_struct_sizes_are_stable() {
    assert_eq!(size_of::<Cell>(), 8);
    assert_eq!(size_of::<CellExtra>(), 24);
    assert_eq!(size_of::<Cluster>(), 16);
    assert_eq!(size_of::<ClusterExtra>(), 64);
    assert_eq!(size_of::<ClusteredLine>(), 72);
    assert_eq!(size_of::<Materialized>(), 56);
    assert_eq!(size_of::<Line>(), 72);
}

/// The layout scratch-buffer path must materialize the same cells as the
/// allocating `visible_cells` path.
#[test]
fn visible_cells_into_matches_visible_cells() {
    let line = Line::cells(vec![
        Cell::space(0, false),
        Cell::space(1, false),
        Cell::null(),
    ]);
    let mut out = Materialized::default();
    line.visible_cells_into(b"", 0, &mut out);
    let expected = line.visible_cells(b"", 0);
    assert_eq!(out.cells, expected.cells);
    assert_eq!(out.extras, expected.extras);
}
