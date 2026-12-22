// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Semantic command layer between the byte parser and the grid. The `Perform`
//! impl decodes dispatches into a [`Command`] and hands it to
//! [`crate::Apply::apply`]. Related commands group into sub-enums, [`Move`],
//! [`Query`], [`ColorCommand`].

use jetfish_protocol::Hyperlink;
pub use vtty::Sgr;

mod charset_marker;
mod codec;
mod csi;
mod dcs;
mod dispatch;
mod esc;
mod kitty_color;
mod osc;
mod sgr;
mod shell_prompt;

pub use charset_marker::CharsetMarker;
pub use codec::{DecodeSeq, EncodeSeq, Encoded};
pub use csi::{Csi, CsiCtx};
pub use dcs::Dcs;
pub use dispatch::{
    CsiHandler, EscHandler, Handler, OscHandler, apply_dcs_query, csi_param_0, csi_param_1,
    dcs_query_kind, dispatch_csi, dispatch_esc, dispatch_osc,
};
pub use esc::Esc;
pub use kitty_color::{KittyColorKey, KittyColorOp, apply as kitty_color_apply};
#[cfg(feature = "std")]
pub use osc::cwd_path;
pub use osc::{Osc, Osc52};
pub use sgr::{for_each_effect, resolve_color, resolve_spec};
pub use shell_prompt::ShellPrompt;

mod types;

pub use types::{ColorCommand, Command, DefaultColor, Move, OscCommand, Query, WindowCommand};
