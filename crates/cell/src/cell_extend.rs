// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-screen extension state.

use std::sync::Arc;

use jetfish_protocol::HashMap;
use jetfish_protocol::Hyperlink;

/// Cell-screen extension slot.
#[derive(Debug, Default)]
pub struct CellExtend {
    /// OSC 8 hyperlink interner: dedups [`Hyperlink`](jetfish_protocol::Hyperlink)
    /// values so every cell shares one `Arc<Hyperlink>` per unique (uri, id).
    pub hyperlink_arcs: HashMap<Hyperlink, Arc<Hyperlink>>,
}
