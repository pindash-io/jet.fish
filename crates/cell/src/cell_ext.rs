// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Host extension state for a cell screen.

use alloc::sync::Arc;

use jetfish_protocol::{HashMap, Hyperlink};

/// The host extension state for a [`crate::CellScreen`].
#[derive(Debug, Default)]
pub struct CellExt {
    /// The `OSC 8` hyperlink interner.
    pub hyperlink_arcs: HashMap<Hyperlink, Arc<Hyperlink>>,
}
