// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The cell-grid terminal: [`CellScreen`] (the grid) and [`CellTerm`] (the
//! engine shell).
//!
//! Every module is private; the crate exposes one flat surface.
//!
//! - `screen`: the grid, its apply/edit passes, and the `Command` executor.
//! - `line`: the [`Line`] row type, clustered and materialized.
//! - `term`: [`CellTerm`] and its layout cache.
//! - `backend`: the engine backend that spawns a [`CellTerm`].
//! - `cell_extend`: the extension trait hosts implement over the grid.
//! - `url`: OSC 8 hyperlink lookup over the visible grid.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]

mod backend;
mod cell_extend;
mod line;
mod screen;
mod term;
mod url;

pub(crate) use url::url_at;

pub use backend::{CellBackend, CellConfig};
pub use cell_extend::CellExtend;
pub use line::{Cell, CellExtra, ClusteredLine, Line, Materialized, StyleSet};
pub use screen::{CellScreen, CellState};
pub use term::layout::helpers::{
    BgRun, CellSpansBuilder, block_cursor_outline, cell_at_col, cell_bg_rect,
    cell_decoration_quads, cell_spans, color_at, dashed_underline,
    flush_bg_run, shape_hash,
};
pub use term::layout::take_shape_misses;
pub use term::{
    CellTerm, CellTermExtend, LayoutCache, LayoutKey, LineGlyphs, LineShape,
    PollSignals, ScrollbackArchive, SelectionState, bench_term,
};
