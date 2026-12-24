// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Screen-agnostic terminal primitives.
//!
//! Span and cell-width model, text helpers, hashing, and the shared runtime
//! knobs. `SGR` attrs live in `jetfish_style`, colors in `jetfish_color`, and
//! grid geometry in `jetfish_geometry`.
//!
//! Some key types are:
//!
//! - [`Span`]/[`Spans`] are a line's sorted color spans.
//! - [`Hyperlink`] is an `OSC 8` link target.
//! - [`Debounce`] is the input/layout quiet-gap tuning.
//! - [`Activity`] and [`Progress`] drive title/spinner updates.
//!
//! # Examples
//!
//! [`Debounce`] tunes when a burst of input is interactive:
//!
//! ```
//! use jetfish_protocol::Debounce;
//! use core::time::Duration;
//!
//! let d = Debounce::DEFAULT;
//! // A small burst, a keypress is always interactive.
//! assert!(d.is_interactive(Duration::from_millis(0), 10));
//! // A large burst with no quiet gap is a continuous stream.
//! assert!(!d.is_interactive(Duration::from_millis(0), 1000));
//! ```
//!
//! # Features
//!
//! - `simd`, enabled by default, SIMD parser and width dispatch.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
extern crate alloc;

mod cell_point;
mod wake;
pub use cell_point::{CellPoint, SelectionKind};
pub use wake::WakeCallback;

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

mod insc;
pub use insc::{IndicJoin, Insc, indic_join_override, insc, is_preposed_vowel};

mod width;
pub use width::{
    Boundary, EmojiTrace, SplitBoundaries, TextWidths, cell_col_byte, cell_col_byte_widths,
    char_cell_width, classify_cell, decrcra_checksum, grapheme_end, grapheme_start,
    grapheme_tail_end, joins_following_base, joins_preceding_base, line_cell_width, splice_offset,
    wrap_width,
};
mod hyperlink;
pub use hyperlink::Hyperlink;

mod text;
mod uri;
mod util;
pub use text::{WORD_BOUNDARIES, line_start_byte, semantic_word_bounds, text_line_ranges};
pub use util::{hex_decode, hex_encode};

mod input;
pub use input::{AltScreenSwitch, alt_screen_action, encode_mouse_report, select_press_encoding};
pub use uri::percent_decode;

mod hash;
pub use hash::{Entry, FixedState, HashMap, HashSet, new_hasher};
