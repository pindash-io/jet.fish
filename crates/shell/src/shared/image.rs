// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal image state.

use alloc::vec::Vec;

use jetfish_command::dcs_query_kind;
use jetfish_image::{ImageCtx, ImageParsers, MAX_IMAGE_PAYLOAD, ParseOutcome};

/// The terminal image state, Sixel / kitty / iTerm2. The
/// rendered per-buffer image
/// lives in the concrete [`State`](crate::State).
#[derive(Debug)]
pub struct ImageState {
    /// The buffer for a `DCS q` / `APC _G` image payload: `(final_byte, bytes)`.
    pub image_buf: Option<(u8, Vec<u8>)>,
    /// The buffer for a `DCS` query, `DCS $ q` `DECRQSS` / `DCS + q` `XTGETTCAP`.
    ///
    /// `(hex_encoded, payload)`. Buffered on hook, decoded on unhook.
    pub dcs_query: Option<(bool, Vec<u8>)>,
    /// The registered image parsers, kitty + Sixel built-ins, plus custom.
    pub parsers: ImageParsers,
}

impl Default for ImageState {
    #[inline]
    fn default() -> Self {
        Self { image_buf: None, dcs_query: None, parsers: ImageParsers::default_parsers() }
    }
}

impl ImageState {
    /// Begins a `DCS`/APC payload. A query, `DCS $ q` `DECRQSS` / `DCS + q`
    /// `XTGETTCAP`, or an image, `DCS q` / `APC _G`.
    pub fn begin(&mut self, ints: &[u8], final_byte: u8) {
        if let Some(hex) = dcs_query_kind(ints, final_byte) {
            self.dcs_query = Some((hex, Vec::new()));
        } else {
            // Small sixel/kitty payloads dominate; reserve so the per-byte
            // push does not reallocate, ~8 growths per short `DCS` otherwise.
            self.image_buf = Some((final_byte, Vec::with_capacity(256)));
        }
    }

    /// Pushes `byte` into the active `DCS` payload buffer, query or image,
    /// capped at [`MAX_IMAGE_PAYLOAD`].
    pub fn push(&mut self, byte: u8) {
        self.push_slice(&[byte]);
    }

    /// Bulk-appends into the active `DCS` payload, query or image, capped
    /// at [`MAX_IMAGE_PAYLOAD`], in one extend rather than a per-byte `push`.
    pub fn push_slice(&mut self, bytes: &[u8]) {
        let buf = self
            .dcs_query
            .as_mut()
            .map(|(_, b)| b)
            .or_else(|| self.image_buf.as_mut().map(|(_, b)| b));
        let Some(buf) = buf else { return };
        let rem = MAX_IMAGE_PAYLOAD.saturating_sub(buf.len());
        buf.extend_from_slice(&bytes[..bytes.len().min(rem)]);
    }

    /// Takes the buffered `DCS` query, `(hex_encoded, payload)`, if any.
    #[must_use]
    #[inline]
    pub const fn take_query(&mut self) -> Option<(bool, Vec<u8>)> {
        self.dcs_query.take()
    }

    /// Offers the buffered image payload to each registered parser. The
    /// first recognizer wins.
    #[must_use]
    pub fn finish_image(&mut self, ctx: ImageCtx) -> ParseOutcome {
        let Some((final_byte, payload)) = self.image_buf.take() else {
            return ParseOutcome::Skip;
        };
        let mut outcome = ParseOutcome::Skip;
        for parser in self.parsers.iter_mut() {
            match parser.parse(&payload, final_byte, ctx) {
                ParseOutcome::Skip => continue,
                done @ (ParseOutcome::Consumed | ParseOutcome::Handled(_)) => {
                    outcome = done;
                    break;
                }
            }
        }
        outcome
    }
}
