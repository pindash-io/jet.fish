// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! DCS (`ESC P`) codec.
//!
//! Raw dispatch shape plus encode/decode.

use smallvec::SmallVec;
use vtty::{Event, TermFlags};

use super::codec::{DecodeSeq, EncodeSeq, Encoded};
use super::{Command, Query};

/// A raw `DCS` dispatch (`ESC P ... ESC \`).
#[derive(Debug, Clone, Copy)]
pub struct Dcs<'a> {
    /// The DCS parameter values.
    pub params: &'a [i32],
    /// The intermediate bytes (`$`, `+`, `=`, ...).
    pub ints: &'a [u8],
    /// The final byte (`q`, `s`, ...).
    pub final_byte: u8,
    /// The payload bytes (before `ESC \`).
    pub payload: &'a [u8],
}

impl<'a> Dcs<'a> {
    /// Builds a raw DCS sequence from its dispatch parts.
    #[must_use]
    pub const fn new(params: &'a [i32], ints: &'a [u8], final_byte: u8, payload: &'a [u8]) -> Self {
        Self { params, ints, final_byte, payload }
    }
}

impl DecodeSeq for Dcs<'_> {
    fn decode(self) -> Option<Command> {
        let cmd = match self.final_byte {
            // DECRQSS (`DCS $ q <setting> st`).
            b'q' if self.ints.contains(&b'$') => {
                Command::Query(Query::Setting(self.payload.to_vec()))
            }
            // `XTGETTCAP` (`DCS + q <hex> st`): the payload is hex.
            b'q' if self.ints.contains(&b'+') => {
                Command::Query(Query::Termcap(jetfish_protocol::hex_decode(self.payload)))
            }
            // Legacy iTerm2 synchronized updates (`DCS = 1 s` begin,
            // `DCS = 2 s` end).
            b's' if self.ints.contains(&b'=') => {
                let param = *self.params.first()?;
                if !matches!(param, 1 | 2) {
                    return None;
                }
                Command::SetMode { mode: TermFlags::SYNC_OUTPUT, on: param == 1 }
            }
            // Kitty graphics / Sixel: needs the stateful reassembly path,
            // not decodable to a single Command here.
            _ => return None,
        };
        Some(cmd)
    }
}

impl EncodeSeq for Dcs<'_> {
    fn encode(self) -> Encoded {
        // DCS params never carry colon separators (the parser's `hook`
        // callback has no `sep`), so `Event::DcsHook` is a faithful
        // re-encoding.
        let mut params = SmallVec::new();
        params.extend_from_slice_copy(self.params);
        let mut intermediates = SmallVec::new();
        intermediates.extend_from_slice_copy(self.ints);
        let mut out = Encoded::new();
        Event::DcsHook { params, intermediates, final_byte: self.final_byte }.write_bytes(&mut out);
        out.extend_from_slice_copy(self.payload);
        Event::DcsUnhook.write_bytes(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use vtty::TermFlags;

    use super::*;

    #[test]
    fn dcs_codec() {
        // DECRQSS (`DCS $ q <setting> st`).
        let dcs = Dcs::new(&[], b"$", b'q', b"r");
        assert_eq!(dcs.encode().as_ref(), b"\x1bP$qr\x1b\\");
        assert_eq!(dcs.decode(), Some(Command::Query(Query::Setting(b"r".to_vec()))));

        // XTGETTCAP (`DCS + q <hex> st`).
        let dcs = Dcs::new(&[], b"+", b'q', b"524742");
        assert_eq!(dcs.encode().as_ref(), b"\x1bP+q524742\x1b\\");
        assert_eq!(dcs.decode(), Some(Command::Query(Query::Termcap(b"RGB".to_vec()))));

        // Legacy iTerm2 sync begin (`DCS = 1 s`).
        let dcs = Dcs::new(&[1], b"=", b's', b"");
        assert_eq!(dcs.encode().as_ref(), b"\x1bP=1s\x1b\\");
        assert_eq!(dcs.decode(), Some(Command::SetMode { mode: TermFlags::SYNC_OUTPUT, on: true }));
    }
}
