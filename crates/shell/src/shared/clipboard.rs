// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC 52` clipboard state.

use alloc::vec::Vec;

use jetfish_command::Osc52;

/// The `OSC 52` payload, the access policy, and any pending read-query
/// selector.
#[derive(Debug, Default)]
pub struct Clipboard {
    /// The clipboard payload set by `OSC 52`, base64 bytes.
    pub payload: Option<Vec<u8>>,
    /// The `OSC 52` access policy.
    pub policy: Osc52,
    /// The queued `OSC 52` read query selector.
    pub pending_query: Option<u8>,
}
