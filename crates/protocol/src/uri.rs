// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! URL-percent decoding and `OSC 7` working-directory URIs.

use alloc::string::String;
use alloc::vec::Vec;

/// Percent-decodes a URL-encoded byte string.
///
/// `%xx` decodes to a byte. Invalid escapes, `%` not followed by two hex
/// digits, are kept literally.
#[must_use]
pub fn percent_decode(bytes: &[u8]) -> String {
    const fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(bytes.len());
    // Split on `%`. A valid `%xx` prefix decodes, and an invalid `%` is literal.
    let mut parts = bytes.split(|&b| b == b'%');
    if let Some(first) = parts.next() {
        out.extend(first);
    }
    for part in parts {
        let decoded = match part {
            [h, l, rest @ ..] => hex(*h).zip(hex(*l)).map(|(h, l)| (h << 4 | l, rest)),
            _ => None,
        };
        match decoded {
            Some((byte, rest)) => {
                out.push(byte);
                out.extend(rest);
            }
            None => {
                out.push(b'%');
                out.extend(part);
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
