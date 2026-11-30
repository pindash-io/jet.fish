// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The command model and its apply contract: the byte parser decodes into a
//! [`Command`], a screen applies it through [`Apply::apply`]. The crate owns
//! the parsers, the codec and the [`Commands`] buffer.
//!
//! Every module is private; the crate exposes one flat surface.
//!
//! - The model: [`Command`] with [`Move`], [`Query`], [`OscCommand`],
//!   [`WindowCommand`], [`ColorCommand`], [`DefaultColor`], plus [`Sgr`],
//!   [`Hyperlink`], and [`ShellPrompt`].
//! - Parsing: [`Csi`], [`Dcs`], [`Esc`], [`Osc`], [`KittyColorOp`], and the
//!   [`Handler`]s they dispatch into.
//! - Applying: [`Apply`] and the [`Commands`] buffer.
//! - Codec: [`EncodeSeq`] and [`DecodeSeq`].
//! - Replies: [`QueryContext`], the report formatters, and
//!   [`TERMINAL_NAME`]/[`TERMINAL_VERSION`].

#![warn(missing_debug_implementations)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]
mod command;
mod commands;
mod notification;
mod query;

pub use command::{
    ColorCommand, Command, Csi, CsiCtx, CsiHandler, Dcs, DecodeSeq,
    DefaultColor, EncodeSeq, Encoded, Esc, EscHandler, Handler, Hyperlink,
    KittyColorKey, KittyColorOp, Marker, Move, Osc, Osc52, OscCommand,
    OscHandler, Query, Sgr, ShellPrompt, WindowCommand, apply_dcs_query,
    cwd_path, dcs_query_kind, dispatch_csi, dispatch_esc, dispatch_osc,
    for_each_effect, kitty_color_apply, resolve_color, resolve_spec,
};
pub use commands::{Apply, Commands};
pub use notification::Notification;
pub use notification::{parse_osc99, parse_osc777};
pub use query::{
    QueryContext, color_scheme_report, color_stack_report, decrcra_reply_for,
    decrqm_status, decrqss_cursor_style, decrqss_sgr, decrqss_tab_stops,
    in_band_resize_report, termcap_reply,
};
pub use query::{TERMINAL_NAME, TERMINAL_VERSION};
