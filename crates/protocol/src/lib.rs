// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Screen-agnostic primitives: the span and cell-width model, text
//! helpers, hashing, and the shared runtime knobs. SGR attrs live in
//! `jetfish_style`, colors in `jetfish_color`, and grid geometry in
//! `jetfish_geometry`.
//!
//! Some key types are:
//!
//! - [`Span`]/[`Spans`] are a line's sorted color spans.
//! - [`Hyperlink`] is an OSC 8 link target.
//! - [`Debounce`] is the input/layout quiet-gap tuning.
//! - [`Activity`] and [`Progress`] drive title/spinner updates.
//!
//! # Features
//!
//! The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:
//!
//! - `simd` (enabled by default): SIMD parser and width dispatch.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]

mod cell_point;
mod wake;
pub use cell_point::CellPoint;
pub use wake::{WakeCallback, WakeSlot};

mod debounce;
mod error;
pub use debounce::{ALT_RELAYOUT_MS, Debounce, ECHO_BYTES, INTERACTIVE_GAP_MS, STREAM_RELAYOUT_MS};
pub use error::{Error, Result};

mod activity;
mod progress;
pub use activity::Activity;
pub use progress::Progress;

mod span;
pub use span::{Span, Spans};

mod width;
pub use width::{
    EmojiTrace, SplitBoundaries, cell_col_byte, cell_col_byte_ceil_from_widths,
    cell_col_byte_from_widths, char_cell_width, classify_cell, decrcra_checksum,
    grapheme_end_from_widths, grapheme_tail_end, grapheme_tail_end_from_widths, line_cell_width,
    splice_offset, split_widths, wrap_width,
};

mod hyperlink;
pub use hyperlink::Hyperlink;

mod text;
mod uri;
mod util;
pub use text::{WORD_BOUNDARIES, line_start_byte, semantic_word_bounds, text_line_ranges};
pub use util::{MAX_THREAD_OVERRIDE, env_usize, hex_decode, hex_encode, write_fd_all};

mod input;
pub use input::{AltScreenSwitch, alt_screen_action, encode_mouse_report, select_press_encoding};
pub use uri::{cwd_path, percent_decode};

mod hash;
pub use hash::{FixedState, HashMap, HashSet, new_hasher};
