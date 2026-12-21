// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Byte helpers.
//!
//! Hex encode and decode.

use alloc::string::String;
use alloc::vec::Vec;

/// Decodes a hex-encoded byte string.
///
/// Handles `DECRQSS`/`XTGETTCAP` payloads. Invalid input decodes to empty.
#[must_use]
pub fn hex_decode(bytes: &[u8]) -> Vec<u8> {
    vtty::const_hex::decode(bytes).unwrap_or_default()
}

/// Encodes `bytes` as lowercase hex pairs.
#[must_use]
pub fn hex_encode(bytes: &[u8]) -> String {
    vtty::const_hex::encode(bytes)
}
