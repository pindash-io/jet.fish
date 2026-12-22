// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Run extras, the hyperlink, styled marks and per-char widths a rare
//! run carries.

use alloc::sync::Arc;
use alloc::vec::Vec;

use jetfish_protocol::Hyperlink;
use smallvec::SmallVec;

/// The rare per-run data, indexed from `Run::extra_idx`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunExtra {
    pub(super) hyperlink: Option<Arc<Hyperlink>>,
    pub(super) styles: Option<Vec<u16>>,
    /// The per-char widths.
    pub(super) widths: Option<SmallVec<u8, 8>>,
}
