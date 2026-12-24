// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `DCS`/APC dispatch.
//!
//! Sixel, kitty graphics, `DECRQSS`, `XTGETTCAP`, iTerm2 sync.

use jetfish_command::{Apply, Command, Handler};
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
use jetfish_command::apply_dcs_query;
use vtty::TermFlags;

use crate::screen::CellScreen;

/// A `DCS` / APC sequence.
pub(crate) struct Dcs;

impl Handler<CellScreen> for Dcs {
    fn dcs_hook(&mut self, s: &mut CellScreen, params: &[i32], ints: &[u8], final_byte: u8) {
        s.flush();
        // Legacy iTerm2 synchronized updates, `DCS = 1 s` begin, `DCS = 2 s` end: the
        // pre-2026 form of `CSI ?2026h/l`.
        if final_byte == b's' && ints.contains(&b'=') {
            let Some(n) = params.first() else {
                return;
            };
            if matches!(n, 1 | 2) {
                s.apply(Command::SetMode { mode: TermFlags::SYNC_OUTPUT, on: *n == 1 });
            }
            #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
            return;
        }
        // `DECRQSS`, `DCS $ q <setting> ST` and `XTGETTCAP`, `DCS + q <hex> ST`
        // are tiny queries, distinct from the image payloads.
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        s.shared.image.begin(ints, final_byte);
    }

    #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
    fn dcs_put(&mut self, s: &mut CellScreen, byte: u8) {
        s.shared.image.push(byte);
    }

    #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
    fn dcs_unhook(&mut self, s: &mut CellScreen) {
        // A buffered `DCS` query, `DECRQSS` / `XTGETTCAP` is applied first.
        if let Some((hex, payload)) = s.shared.image.take_query() {
            apply_dcs_query(s, payload, hex);
            return;
        }
        let ctx = jetfish_image::ImageCtx {
            cursor_col: s.cursor.x + 1,
            cursor_row: s.cursor.y.saturating_sub(s.viewport_start()) + 1,
            screen_start: s.viewport_start(),
        };
        let jetfish_image::ParseOutcome::Handled(parsed) = s.shared.image.finish_image(ctx) else {
            return;
        };
        let image_changed = parsed.clear_image
            || parsed.delete_id.is_some()
            || parsed.delete_image_id.is_some()
            || parsed.image.is_some();
        if parsed.clear_image {
            s.buf.clear_images();
        }
        if let Some(delete_id) = parsed.delete_id {
            s.buf.delete_image(delete_id);
        }
        if let Some(delete_image_id) = parsed.delete_image_id {
            s.buf.delete_image(delete_image_id);
        }
        if let Some(image) = parsed.image {
            let advance = parsed.advance_cursor && (image.cell_size.x > 0 || image.cell_size.y > 0);
            let (cols, rows) = (image.cell_size.x, image.cell_size.y);
            s.buf.place_image(image);
            if advance {
                // kitty `C=0` default: move right `c` / down `r-1` cells
                // so following text lands after the image.
                let new_col = s.cursor.x + cols as usize;
                let new_row = s.cursor.y + rows.saturating_sub(1) as usize;
                s.set_cursor(new_col, new_row);
            }
        }
        if image_changed {
            s.bump_content();
        }
        if let Some(reply) = parsed.reply {
            s.push_reply(reply.as_bytes());
        }
    }
}
