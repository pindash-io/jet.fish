// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `vtty` [`Perform`] impl for [`CellScreen`]. CSI/ESC/OSC use the shared
//! handlers; print and DCS stay cell-screen specific.

use compact_str::CompactString;
use glam::USizeVec2;

use vtty::Perform;
use vtty::{ColorId, SgrFlags, TermFlags};
use vtty_status::PerformProgramStatus;

use jetfish_command::{
    Apply, CsiHandler, EscHandler, Handler, Move, Osc52, OscHandler,
};
use jetfish_protocol::Attrs;
use jetfish_protocol::CursorPos;

mod dcs;
mod print;

use crate::CellScreen;

impl CellScreen {
    /// Whether the fused `print_line`/`print_crlf_line` ASCII fast path is
    /// valid: no buffered pending run, no SS2/SS3 single shift, the ASCII
    /// charset, and LNM off (bare lf is an index, CRLF homes via the cr).
    #[inline]
    fn fused_ascii_line_ok(&self) -> bool {
        self.pending.is_empty()
            && self.buf.scs.ascii_fast
            && !self.buf.flags.contains(TermFlags::LINEFEED)
    }

    /// The common `print_line`/`print_crlf_line` body: the fused ASCII fast
    /// path and the general path differ only in the `crlf` carriage-return.
    /// LNM is off in the fast path (gated by [`Self::fused_ascii_line_ok`]),
    /// so the line end is `index()`, not `newline()`.
    #[inline]
    fn print_line_impl(&mut self, s: &[u8], crlf: bool) {
        if self.fused_ascii_line_ok() {
            print::Print.print_bytes_ascii_line(self, s);
            self.reset_line_end();
            if crlf {
                self.carriage_return();
            }
            self.index_line();
            return;
        }
        self.print_bytes(s);
        self.flush();
        self.reset_line_end();
        if crlf {
            self.carriage_return();
        }
        self.index_or_newline();
    }

    /// The line ended: the next mark attaches to the char at the cursor (not
    /// the base before it), and the trailing-char state clears.
    #[inline]
    fn reset_line_end(&mut self) {
        self.set_zwj_open(false);
        self.last_char = None;
    }

    /// Apply a direct SGR from the raw params (no buffered text). Returns
    /// true when the params matched one of the common forms: reset, ANSI
    /// color, 256-color, or bold+truecolor, and the pen was updated.
    pub(crate) fn direct_sgr(
        &mut self,
        params: &[i32],
        grapheme_open: bool,
    ) -> bool {
        let pen = match params {
            [] | [0] => Attrs::DEFAULT,
            [code @ (30..=37)] => {
                self.pen.with_fg(ColorId((code - 30) as u16))
            }
            [code @ (40..=47)] => {
                self.pen.with_bg(ColorId((code - 40) as u16))
            }
            [code @ (90..=97)] => {
                self.pen.with_fg(ColorId((code - 82) as u16))
            }
            [code @ (100..=107)] => {
                self.pen.with_bg(ColorId((code - 92) as u16))
            }
            [48, 5, n] if matches!(n, 0..=255) => {
                self.pen.with_bg(ColorId(*n as u16))
            }
            [38, 5, n] if matches!(n, 0..=255) => {
                self.pen.with_fg(ColorId(*n as u16))
            }
            [1, 38, 2, r, g, b] => {
                let id = self
                    .palette_mut()
                    .insert_rgb(vtty::rgb_to_u32(*r, *g, *b));
                self.pen.apply_flags(SgrFlags::BOLD, true).with_fg(id)
            }
            [1, 48, 2, r, g, b] => {
                let id = self
                    .palette_mut()
                    .insert_rgb(vtty::rgb_to_u32(*r, *g, *b));
                self.pen.apply_flags(SgrFlags::BOLD, true).with_bg(id)
            }
            _ => return false,
        };
        self.pen = pen;
        if grapheme_open {
            self.open_grapheme();
        }
        true
    }

    /// Place a decoded kitty image at the cursor, advancing past it unless the
    /// command asked otherwise.
    #[cfg(feature = "kitty")]
    pub(crate) fn place_kitty_image(
        &mut self,
        img: &jetfish_image::KittyImage,
    ) {
        let ctx = jetfish_image::ImageCtx {
            cursor_col: self.cursor.x + 1,
            cursor_row: self.cursor.y.saturating_sub(self.viewport_start())
                + 1,
            screen_start: self.viewport_start(),
        };
        let Some(image) = jetfish_image::place_kitty(img, ctx) else {
            return;
        };
        let cell = self.shared.cell.max(USizeVec2::ONE);
        let cols = (image.size.x as usize).div_ceil(cell.x);
        let rows = (image.size.y as usize).div_ceil(cell.y);
        self.buf.place_image(image);
        self.bump_content();
        if !img.meta.cursor_move {
            return;
        }
        self.set_cursor(
            self.cursor.x + cols,
            self.cursor.y + rows.saturating_sub(1),
        );
    }

    /// Decode + place an iTerm2 inline image (png) at the cursor, then move
    /// the cursor past it unless `doNotMoveCursor=1`.
    #[cfg(feature = "iterm2")]
    pub(crate) fn place_iterm2_image(
        &mut self,
        img: &jetfish_image::Iterm2Image,
    ) {
        let ctx = jetfish_image::ImageCtx {
            cursor_col: self.cursor.x + 1,
            cursor_row: self.cursor.y.saturating_sub(self.viewport_start())
                + 1,
            screen_start: self.viewport_start(),
        };
        let Some(image) = jetfish_image::place_iterm2(img, ctx) else {
            return;
        };
        let cell = self.shared.cell.max(USizeVec2::ONE);
        let cols = (image.size.x as usize).div_ceil(cell.x);
        let rows = (image.size.y as usize).div_ceil(cell.y);
        self.buf.place_image(image);
        self.bump_content();
        if img.do_not_move_cursor {
            return;
        }
        self.set_cursor(
            self.cursor.x + cols,
            self.cursor.y + rows.saturating_sub(1),
        );
    }
}

/// OSC 7501 report → store it. `osc_dispatch` routes it before the built-in
/// handler.
impl PerformProgramStatus for CellScreen {
    fn program_status(&mut self, status: vtty_status::ProgramStatus) {
        self.set_program_status(status);
    }
}

impl Perform for CellScreen {
    fn print(&mut self, c: char) {
        print::Print.print(self, c);
    }

    fn print_bytes(&mut self, s: &[u8]) {
        print::Print.print_bytes(self, s);
    }

    /// Batched non-ASCII print: the parser already coalesces consecutive
    /// code points into one `print_codepoints` call; the cell screen pushes
    /// width-consuming runs into the pending buffer in bulk.
    fn print_codepoints(&mut self, codepoints: &[u32]) {
        print::Print.print_codepoints(self, codepoints);
    }

    /// Fused `print_bytes` + bare `\n` (the raw-lf streaming hot path).
    fn print_line(&mut self, s: &[u8]) {
        self.print_line_impl(s, false);
    }

    /// Fused `print_bytes` + `\r` + `\n` (the opost/PTY streaming hot path).
    fn print_crlf_line(&mut self, s: &[u8]) {
        self.print_line_impl(s, true);
    }

    /// Fused CUP/HVP + printable run (`CSI r;c H <ascii>`): move-then-print
    /// in one dispatch. The parser only fuses plain `H`/`f` (no
    /// intermediates), so the `csi_dispatch` re-entry and its `final_byte` /
    /// intermediates gate are redundant here.
    fn print_cup(&mut self, params: &[i32], final_byte: u8, bytes: &[u8]) {
        debug_assert!(
            matches!(final_byte, b'H' | b'f'),
            "print_cup fuses CUP/HVP only"
        );
        if self.pending.is_empty() {
            let mut pos = CursorPos::new(
                params.get(1).copied().unwrap_or(1).max(1) as usize - 1,
                params.first().copied().unwrap_or(1).max(1) as usize - 1,
            );
            if self.buf.flags.contains(TermFlags::ORIGIN) {
                let ctx = self.decode_ctx();
                pos = (pos + CursorPos::new(ctx.margin.x, ctx.scroll.x))
                    .min(CursorPos::new(ctx.margin.y, ctx.scroll.y));
            }
            self.move_to(pos);
            self.close_grapheme();
            self.set_zwj_open(false);
        } else {
            // Buffered wide grapheme: the general CSI path flushes it first.
            self.csi_dispatch(params, 0, &[], final_byte);
        }
        self.print_bytes(bytes);
    }

    fn execute(&mut self, b: u8) {
        self.close_grapheme();
        print::Print.execute(self, b);
        // C0 controls (lf/cr/bs/del/ht/…) are grapheme-breaking.
        self.set_zwj_open(false);
    }

    fn csi_dispatch(
        &mut self,
        params: &[i32],
        sep: u16,
        ints: &[u8],
        final_byte: u8,
    ) {
        // Direct CUP (`CSI r;c H` / `f`) with nothing buffered: skips the
        // CsiHandler flush and the grapheme save/restore below, matching
        // `dispatch_csi`'s H/f arm.
        if matches!(final_byte, b'H' | b'f')
            && ints.is_empty()
            && self.pending.is_empty()
        {
            let mut pos = CursorPos::new(
                params.get(1).copied().unwrap_or(1).max(1) as usize - 1,
                params.first().copied().unwrap_or(1).max(1) as usize - 1,
            );
            // DECOM normalization is the rare case: defer the full CsiCtx
            // construction to it (the common path only needs the origin bit).
            if self.buf.flags.contains(TermFlags::ORIGIN) {
                let ctx = self.decode_ctx();
                pos = (pos + CursorPos::new(ctx.margin.x, ctx.scroll.x))
                    .min(CursorPos::new(ctx.margin.y, ctx.scroll.y));
            }
            self.move_to(pos);
            self.close_grapheme();
            self.set_zwj_open(false);
            return;
        }
        // SGR (`m`), REP (`b`) and DECSTBM (`r`) are non-breaking (UAX #29
        // GB9): a 0-width mark after an SGR still attaches to the base before
        // it. `CsiHandler.csi` resets `grapheme_open`, so restore it here.
        let non_breaking = matches!(final_byte, b'm' | b'b' | b'r');
        let grapheme_open = self.grapheme_open();
        // Close the grapheme before the CSI only when it was open; a closed
        // grapheme needs no save/restore round-trip (the empty-pending flush
        // leaves it closed, and a non-empty flush resets it to closed).
        if grapheme_open {
            self.close_grapheme();
        }
        // Direct SGR with no buffered text: apply the pen straight from the
        // raw params, skipping the CsiHandler flush + dispatch_csi +
        // parse_effects + apply_effect chain (the per-word SGR corpus shapes).
        if final_byte == b'm'
            && ints.is_empty()
            && self.pending.is_empty()
            && self.direct_sgr(params, grapheme_open)
        {
            return;
        }
        // Relative motion, erase and single modes need no grapheme
        // save/restore: they are controls, so the open grapheme closes and
        // stays closed. Placed after the SGR path, which is the one shape
        // frequent enough to deserve no prologue at all.
        if self.pending.is_empty() {
            match final_byte {
                b'm' => {}
                b'A' | b'k' | b'B' | b'e' | b'C' | b'a' | b'D' | b'j'
                    if ints.is_empty() =>
                {
                    let n =
                        params.first().copied().unwrap_or(1).max(1) as usize;
                    let m = match final_byte {
                        b'A' | b'k' => Move::Up(n),
                        b'B' | b'e' => Move::Down(n),
                        b'C' | b'a' => Move::Right(n),
                        _ => Move::Left(n),
                    };
                    self.close_grapheme();
                    self.dispatch_move(m);
                    self.set_zwj_open(false);
                    return;
                }
                b'h' | b'l' if ints.len() <= 1 => {
                    // Single private/public mode: the same shape
                    // `dispatch_csi` takes, minus the flush and context.
                    let private = ints == b"?";
                    if (private || ints.is_empty())
                        && let [code] = params
                        && !(private && *code == 1048)
                    {
                        self.close_grapheme();
                        self.dispatch_mode(*code, private, final_byte == b'h');
                        self.set_zwj_open(false);
                        return;
                    }
                }
                b'J' | b'K' if ints.is_empty() || ints == b"?" => {
                    self.close_grapheme();
                    self.dispatch_erase(
                        params.first().copied().unwrap_or(0).clamp(0, 255)
                            as u8,
                        final_byte == b'K',
                        ints == b"?",
                    );
                    self.set_zwj_open(false);
                    return;
                }
                _ => {}
            }
        }
        CsiHandler.csi(self, params, sep, ints, final_byte);
        if final_byte == b'b' {
            // REP's `repeat_char` already re-opened the grapheme (the next
            // mark attaches to the repeated base): keep that, don't restore
            // the pre-CSI value.
            return;
        }
        if non_breaking {
            if grapheme_open {
                self.open_grapheme();
            }
            return;
        }
        self.set_zwj_open(false);
    }

    fn esc_dispatch(&mut self, ints: &[u8], byte: u8) {
        self.close_grapheme();
        EscHandler.esc(self, ints, byte);
        self.set_zwj_open(false);
    }

    fn hook(&mut self, params: &[i32], ints: &[u8], final_byte: u8) {
        self.close_grapheme();
        dcs::Dcs.dcs_hook(self, params, ints, final_byte);
        self.set_zwj_open(false);
    }

    fn put(&mut self, byte: u8) {
        dcs::Dcs.dcs_put(self, byte);
    }

    fn put_slice(&mut self, bytes: &[u8]) {
        // DCS payload bulk append: the kitty `_G` corpus is a single 4 KB
        // base64 run per sequence, so the per-byte `put` dispatch is pure
        // overhead.
        self.shared.image.push_slice(bytes);
    }

    fn unhook(&mut self) {
        dcs::Dcs.dcs_unhook(self);
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], bell_terminated: bool) {
        let first = params.first().copied();
        // Extension hooks claim first; fall through to the built-in handler.
        // Check the OSC number here so the common 0/1/52/1337 shapes skip the
        // ProgramStatus parse inside `route_osc_7501`.
        if matches!(first, Some(b"7501")) && self.route_osc_7501(params) {
            return;
        }
        self.close_grapheme();
        // Direct title (OSC 0/1/2) with no buffered text: skip the
        // OscHandler flush + dispatch_osc + Osc::parse + apply chain.
        if self.pending.is_empty()
            && matches!(first, Some(b"0" | b"1" | b"2"))
            && let Some(v) = params.get(1)
        {
            self.set_title(CompactString::from_utf8_lossy(v));
            self.set_zwj_open(false);
            return;
        }
        // Direct clipboard copy (OSC 52;c/p/s;base64) with no buffered text
        // and a permissive policy: skip the same chain.
        if self.pending.is_empty()
            && matches!(first, Some(b"52"))
            && matches!(params.get(1).copied(), Some(b"c" | b"p" | b"s"))
            && let Some(payload) = params.get(2)
            && *payload != b"?"
            && matches!(self.osc_policy(), Osc52::OnlyCopy | Osc52::CopyPaste)
        {
            self.set_clipboard(payload);
            self.set_zwj_open(false);
            return;
        }
        // Direct iTerm2 image (OSC 1337;File=…) with no buffered text.
        #[cfg(feature = "iterm2")]
        if self.pending.is_empty() && matches!(first, Some(b"1337")) {
            if let Some(img) = jetfish_image::parse_iterm2(params) {
                self.place_iterm2_image(&img);
            }
            self.set_zwj_open(false);
            return;
        }
        OscHandler.osc(self, params, bell_terminated);
        self.set_zwj_open(false);
    }
}
