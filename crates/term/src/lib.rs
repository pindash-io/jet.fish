// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Render-facing terminal.
//!
//! Drives the [`CellScreen`] and lays out glyphs directly from its cells.
//!
//! # Features
//!
//! - `hotpath`: per-call hotpath instrumentation.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Layout converts cell coordinates, pixel sizes and glyph counts to the fixed-size fields the render pipeline uses; every value comes from a bounded grid or a font metric"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
use core::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use compact_str::CompactString;
use glam::{U16Vec2, USizeVec2, UVec2, Vec2};
use jetfish_cell::CellScreen;
use jetfish_engine::{
    CellPoint, Display, Geometry, Host, Input, Lifecycle, Selection, SpawnConfig, Theme,
};
use jetfish_geometry::{Font, Grid, ScrollAnchor};
use jetfish_globals::{SCROLLBACK_BURST_TRIM_MIN, scrollback_disk_limit, scrollback_lines};
use jetfish_layout::{cells_for_extent, visible_range_for};
use jetfish_line::Materialized;
use jetfish_log::{TraceFrame, escape_bytes};
use jetfish_protocol::{Activity, Result, new_hasher};
use jetfish_shell::TermInput;

pub(crate) mod layout;

mod archive;
mod backend;
mod bench;
mod cadence;
mod cell_term;
mod lines;
mod scrollback;
mod sync_frame;
mod url;

pub use bench::bench_term;
pub use cell_term::CellTerm;
pub(crate) use cell_term::{IMPLICIT_FRAME_SETTLE, RESIZE_FRAME_SETTLE, SYNC_QUIET_GAP};
pub(crate) use scrollback::archived_text;
pub(crate) use sync_frame::SyncFrame;
pub use url::url_at;

mod display;
mod geometry;
mod host;
mod input;
mod lifecycle;
mod rendering;
mod theme;

mod ext;
mod selection;

pub use archive::ScrollbackArchive;
pub use backend::{CellBackend, CellConfig};
pub use ext::{CellTermExt, PointerState, PollSignals, ResizeState, ScrollbackState, ViewState};
pub use jetfish_engine::SelectionState;
pub use jetfish_layout::helpers::{
    BgRun, CellSpansBuilder, block_cursor_outline, cell_at_col, cell_bg_rect,
    cell_decoration_quads, cell_spans, color_at, dashed_underline, flush_bg_run, shape_hash,
};
pub use jetfish_layout::{LayoutCache, LayoutKey, LineGlyphs, LineShape, ShapingState};
pub use jetfish_shell::TerminalInfo;
pub use layout::take_shape_misses;
