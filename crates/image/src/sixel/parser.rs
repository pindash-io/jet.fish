// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The DEC Sixel parser, `DCS q`.

use alloc::sync::Arc;

use glam::{USizeVec2, UVec2};
use vtty_simd::fearless_simd::Level;
use vtty_simd::{Scanner, dispatch};

use super::decode::decode_sixel;
use crate::parser::{Image, ImageCtx, ImageParser, ParseOutcome, ParsedImage};

/// The DEC Sixel parser, `DCS q`.
///
/// Holds the SIMD scanner, the dispatch level, once. The payload is the full
/// raster.
#[derive(Debug)]
pub struct SixelParser {
    level: Level,
}

impl Default for SixelParser {
    fn default() -> Self {
        Self { level: Scanner::DEFAULT.level }
    }
}

impl ImageParser for SixelParser {
    fn parse(&mut self, payload: &[u8], final_byte: u8, ctx: ImageCtx) -> ParseOutcome {
        // Sixel and legacy kitty graphics share `DCS q`; kitty headers always
        // contain `=`, sixel data never does.
        if final_byte != b'q' || payload.contains(&b'=') {
            return ParseOutcome::Skip;
        }
        let Some(img) = dispatch!(self.level, simd => decode_sixel(simd, payload)) else {
            return ParseOutcome::Skip;
        };
        // `decode_sixel` already emits `RGBA` with `alpha=0` for undrawn pixels, so
        // transparent backgrounds survive instead of becoming opaque black.
        let rgba = img.pixels;
        let viewport_row = ctx.cursor_row.saturating_sub(1);
        ParseOutcome::Handled(ParsedImage {
            image: Some(Image::new_with_sixel(
                USizeVec2::new(ctx.cursor_col.saturating_sub(1), ctx.screen_start + viewport_row),
                UVec2::new(img.width, img.height),
                UVec2::new(img.aspect_x as u32, img.aspect_y as u32),
                Arc::from(rgba),
            )),
            reply: None,
            advance_cursor: false,
            clear_image: false,
            delete_id: None,
            delete_image_id: None,
        })
    }
}
