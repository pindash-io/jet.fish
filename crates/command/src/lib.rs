// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! VT command model and its apply contract.
//!
//! Byte parser decodes into a [`Command`], and a screen applies it through
//! [`Apply::apply`]. The crate owns the parsers, the codec and the [`Commands`]
//! buffer.
//!
//! Every module is private; the crate exposes one flat surface.
//!
//! - [`Command`] models a decoded sequence, with [`Move`], [`Query`],
//!   [`OscCommand`], [`WindowCommand`], [`ColorCommand`] and [`DefaultColor`]
//!   grouping the families, plus [`Sgr`],
//!   [`Hyperlink`](jetfish_protocol::Hyperlink) and [`ShellPrompt`].
//! - [`Csi`], [`Dcs`], [`Esc`], [`Osc`] and [`KittyColorOp`] parse the wire
//!   form, dispatching through their [`Handler`]s.
//! - [`Apply`] and the [`Commands`] buffer hand a decoded command to a screen.
//! - [`EncodeSeq`] and [`DecodeSeq`] round-trip it back to bytes.
//! - [`QueryContext`] and the report formatters answer a query, using the
//!   caller-supplied terminal name and version for the `XTVERSION` reply.
//!
//! # Examples
//!
//! [`Commands`] buffers decoded commands for batch application:
//!
//! ```
//! use jetfish_command::Commands;
//!
//! let mut commands = Commands::new();
//! assert!(commands.is_empty());
//! assert_eq!(commands.len(), 0);
//! commands.clear();
//! ```
//!
//! # Control sequences
//!
//! The commands the docs refer to by name:
//!
//! | Command | Sequence | Meaning |
//! |---|---|---|
//! | `ED` | `CSI Ps J` | Erase display |
//! | `EL` | `CSI Ps K` | Erase line |
//! | `ECH` | `CSI Ps X` | Erase character |
//! | `DECSED` | `CSI ? Ps J` | Selective erase display |
//! | `DECSEL` | `CSI ? Ps K` | Selective erase line |
//! | `DECSECH` | `CSI ? Ps X` | Selective erase character |
//! | `ICH` | `CSI Ps @` | Insert character |
//! | `DCH` | `CSI Ps P` | Delete character |
//! | `IL` | `CSI Ps L` | Insert line |
//! | `DL` | `CSI Ps M` | Delete line |
//! | `REP` | `CSI Ps b` | Repeat the last graphic char |
//! | `SU` | `CSI Ps S` | Scroll up |
//! | `SD` | `CSI Ps T` | Scroll down |
//! | `RI` | `ESC M` | Reverse index |
//! | `SR` | `CSI Ps sp A` | Scroll right |
//! | `SL` | `CSI Ps sp @` | Scroll left |
//! | `CHT` | `CSI Ps I` | Cursor forward tab |
//! | `CBT` | `CSI Ps Z` | Cursor backward tab |
//! | `HTS` | `CSI H` | Set a tab stop |
//! | `TBC` | `CSI Ps g` | Clear a tab stop |
//! | `DECFRA` | `CSI Pt;Pl;Pb;Pr $ x` | Fill rectangle |
//! | `DECCARA` | `CSI Pt;Pl;Pb;Pr $ r` | Change rectangle attributes |
//! | `DECRARA` | `CSI Pt;Pl;Pb;Pr $ t` | Reverse rectangle attributes |
//! | `DECERA` | `CSI Pt;Pl;Pb;Pr $ z` | Erase rectangle |
//! | `DECSC` | `ESC 7` | Save cursor |
//! | `DECRC` | `ESC 8` | Restore cursor |
//! | `DECSCA` | `CSI Ps " q` | Selective erase attribute |
//! | `DECSTBM` | `CSI Ps;Ps r` | Set scroll region |
//! | `DECSLRM` | `CSI Pl;Pr s` | Set left/right margins |
//! | `DECALN` | `ESC # 8` | Alignment test |
//! | `RIS` | `ESC c` | Full reset |
//! | `DECSTR` | `CSI ! p` | Soft reset |
//!
//! # Features
//!
//! - `iterm2` (enabled by default): iTerm2 inline image commands.
//! - `kitty` (enabled by default): kitty graphics protocol commands.
//! - `std` (enabled by default): the host-bound surface (`OSC 7` paths and
//!   terminal-query OS name).

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(missing_debug_implementations)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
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
#[cfg(feature = "std")]
extern crate std;

mod command;
mod commands;
mod notification;
mod query;

#[cfg(feature = "std")]
pub use command::cwd_path;
pub use command::{
    CharsetMarker, ColorCommand, Command, Csi, CsiCtx, CsiHandler, Dcs, DecodeSeq, DefaultColor,
    EncodeSeq, Encoded, Esc, EscHandler, Handler, KittyColorKey, KittyColorOp, Move, Osc, Osc52,
    OscCommand, OscHandler, Query, Sgr, ShellPrompt, WindowCommand, apply_dcs_query, csi_param_0,
    csi_param_1, dcs_query_kind, dispatch_csi, dispatch_esc, dispatch_osc, for_each_effect,
    kitty_color_apply, resolve_color, resolve_spec,
};
pub use commands::{Apply, Commands};
pub use notification::Notification;
pub use query::{
    QueryContext, color_scheme_report, color_stack_report, decrcra_reply_for, decrqm_status,
    decrqss_cursor_style, decrqss_sgr, decrqss_tab_stops, in_band_resize_report,
    is_permanently_reset, termcap_reply,
};
