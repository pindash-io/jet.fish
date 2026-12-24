// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-layout integration tests, grouped by concern.

#![allow(clippy::cast_possible_truncation, reason = "cell/pixel math truncates")]
#![allow(missing_docs, reason = "test module")]
#![allow(unused_imports, reason = "shared by the grouped submodules")]

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};

use glam::U16Vec2;
use helpers::*;
use jetfish_cell::CellScreen;
use jetfish_color::Palette;
use jetfish_engine::{
    CellPoint, Display, Geometry, GlyphBatch, Host, Input, Lifecycle, Rendering, Selection,
    SelectionState, Theme,
};
use jetfish_geometry::Grid;
use jetfish_primitive::{GlyphPrimitive, PathShape, Primitive};
use jetfish_protocol::Spans;
use jetfish_runtime::Term;
use jetfish_term::{
    CellTerm, CellTermExt, PointerState, PollSignals, ResizeState, ScrollbackState, ShapingState,
    ViewState, block_cursor_outline, cell_bg_rect, cell_decoration_quads, cell_spans, shape_hash,
};
use rayon::iter::ParallelIterator;
use vtty::{ColorId, CursorStyle, SgrFlags, UnderlineStyle};

#[path = "layout/helpers.rs"]
mod helpers;

#[path = "layout/indic.rs"]
mod indic;

#[path = "layout/pi_input.rs"]
mod pi_input;

#[path = "layout/render.rs"]
mod render;

#[path = "layout/cells.rs"]
mod cells;
#[path = "layout/complex_cases.rs"]
mod complex_cases;
#[path = "layout/cursor.rs"]
mod cursor;
#[path = "layout/devanagari.rs"]
mod devanagari;
#[path = "layout/emoji.rs"]
mod emoji;
#[path = "layout/engine.rs"]
mod engine;
#[path = "layout/glyphs.rs"]
mod glyphs;
#[path = "layout/images.rs"]
mod images;
#[path = "layout/khmer.rs"]
mod khmer;
#[path = "layout/lao.rs"]
mod lao;
#[path = "layout/marks.rs"]
mod marks;
#[path = "layout/scroll.rs"]
mod scroll;
#[path = "layout/selection.rs"]
mod selection;
#[path = "layout/shape.rs"]
mod shape;
#[path = "layout/spans.rs"]
mod spans;
#[path = "layout/subscript.rs"]
mod subscript;
#[path = "layout/sync.rs"]
mod sync;
#[path = "layout/thai.rs"]
mod thai;
#[path = "layout/tibetan.rs"]
mod tibetan;

