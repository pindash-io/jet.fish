// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `vtty` [`Perform`] impl for [`CellScreen`]. `CSI`/`ESC`/`OSC` use the shared
//! handlers. Print and `DCS` stay cell-screen specific.

use compact_str::CompactString;
use jetfish_command::{
    Apply, CsiHandler, EscHandler, Handler, Move, Osc52, OscHandler, csi_param_0, csi_param_1,
};
use jetfish_geometry::CursorPos;
use jetfish_shell::PollSignals;
use jetfish_style::Attrs;
use vtty::{
    ColorId, DEFAULT_BG_ID, DEFAULT_FG_ID, Perform, PerformProgramStatus, ProgramStatus, SgrFlags,
    TermFlags, UnderlineStyle,
};

mod dcs;
mod print;

use crate::CellScreen;

impl CellScreen {
    /// Returns `true` if the ASCII fast path is valid.
    #[inline]
    fn fused_ascii_line_ok(&self) -> bool {
        self.pending.is_empty()
            && self.buf.scs.ascii_fast
            && !self.buf.flags.contains(TermFlags::LINEFEED)
    }

    /// Runs the `print_line`/`print_crlf_line` body.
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

    /// Resets the line-end state.
    #[inline]
    fn reset_line_end(&mut self) {
        self.set_zwj_open(false);
        self.last_char = None;
    }

    /// Applies a direct `SGR` from the raw params, no buffered text.
    pub(crate) fn direct_sgr(&mut self, params: &[i32], sep: u16, grapheme_open: bool) -> bool {
        match self.compute_sgr_pen(params, sep) {
            Some(pen) => {
                self.pen = pen;
                if grapheme_open {
                    self.open_grapheme();
                }
                true
            }
            None => false,
        }
    }

    /// Computes the pen a direct `SGR` shape applies, or `None` when the
    /// shape needs the general `Effects` iteration.
    fn compute_sgr_pen(&mut self, params: &[i32], sep: u16) -> Option<Attrs> {
        let pen = match *params {
            [] | [0] => Attrs::DEFAULT,
            // Single attribute flags, set and reset forms.
            [1] => self.pen.apply_flags(SgrFlags::BOLD, true),
            [2] => self.pen.apply_flags(SgrFlags::FAINT, true),
            [3] => self.pen.apply_flags(SgrFlags::ITALIC, true),
            [4] => self.pen.with_underline_style(UnderlineStyle::Single),
            [5] => self.pen.apply_flags(SgrFlags::BLINK, true),
            [6] => self.pen.apply_flags(SgrFlags::BLINK_RAPID, true),
            [7] => self.pen.apply_flags(SgrFlags::INVERSE, true),
            [8] => self.pen.apply_flags(SgrFlags::INVISIBLE, true),
            [9] => self.pen.apply_flags(SgrFlags::STRIKETHROUGH, true),
            [21] => self.pen.with_underline_style(UnderlineStyle::Double),
            [22] => self.pen.apply_flags(SgrFlags::BOLD.union(SgrFlags::FAINT), false),
            [23] => self.pen.apply_flags(SgrFlags::ITALIC, false),
            [24] => self.pen.apply_flags(SgrFlags::UNDERLINE, false),
            [25] => self.pen.apply_flags(SgrFlags::BLINK.union(SgrFlags::BLINK_RAPID), false),
            [27] => self.pen.apply_flags(SgrFlags::INVERSE, false),
            [28] => self.pen.apply_flags(SgrFlags::INVISIBLE, false),
            [29] => self.pen.apply_flags(SgrFlags::STRIKETHROUGH, false),
            [53] => self.pen.apply_flags(SgrFlags::OVERLINE, true),
            [55] => self.pen.apply_flags(SgrFlags::OVERLINE, false),
            [code @ (30..=37)] => self.pen.with_fg(ColorId((code - 30) as u16)),
            [code @ (40..=47)] => self.pen.with_bg(ColorId((code - 40) as u16)),
            [code @ (90..=97)] => self.pen.with_fg(ColorId((code - 82) as u16)),
            [code @ (100..=107)] => self.pen.with_bg(ColorId((code - 92) as u16)),
            // Bold + ANSI color, the prompt's `1;36`/`1;35`/`1;31` shapes.
            [1, code @ (30..=37)] => {
                self.pen.apply_flags(SgrFlags::BOLD, true).with_fg(ColorId((code - 30) as u16))
            }
            [1, code @ (40..=47)] => {
                self.pen.apply_flags(SgrFlags::BOLD, true).with_bg(ColorId((code - 40) as u16))
            }
            [1, code @ (90..=97)] => {
                self.pen.apply_flags(SgrFlags::BOLD, true).with_fg(ColorId((code - 82) as u16))
            }
            [1, code @ (100..=107)] => {
                self.pen.apply_flags(SgrFlags::BOLD, true).with_bg(ColorId((code - 92) as u16))
            }
            [38, 5, n @ (0..=255)] => self.pen.with_fg(ColorId(n as u16)),
            [48, 5, n @ (0..=255)] => self.pen.with_bg(ColorId(n as u16)),
            [58, 5, n @ (0..=255)] => self.pen.with_underline_color(Some(ColorId(n as u16))),
            // Truecolor: `X;2;r;g;b` and the colon `X:2::r;g;b` (the empty
            // colorspace slot reads as the `-1` sentinel).
            [38, 2, r, g, b] | [38, 2, -1, r, g, b] => {
                let id = self.palette_mut().insert_rgb(vtty::rgb_to_u32(r, g, b));
                self.pen.with_fg(id)
            }
            [48, 2, r, g, b] | [48, 2, -1, r, g, b] => {
                let id = self.palette_mut().insert_rgb(vtty::rgb_to_u32(r, g, b));
                self.pen.with_bg(id)
            }
            [58, 2, r, g, b] | [58, 2, -1, r, g, b] => {
                let id = self.palette_mut().insert_rgb(vtty::rgb_to_u32(r, g, b));
                self.pen.with_underline_color(Some(id))
            }
            // Bold + truecolor.
            [1, 38, 2, r, g, b] | [1, 38, 2, -1, r, g, b] => {
                let id = self.palette_mut().insert_rgb(vtty::rgb_to_u32(r, g, b));
                self.pen.apply_flags(SgrFlags::BOLD, true).with_fg(id)
            }
            [1, 48, 2, r, g, b] | [1, 48, 2, -1, r, g, b] => {
                let id = self.palette_mut().insert_rgb(vtty::rgb_to_u32(r, g, b));
                self.pen.apply_flags(SgrFlags::BOLD, true).with_bg(id)
            }
            [1, 58, 2, r, g, b] | [1, 58, 2, -1, r, g, b] => {
                let id = self.palette_mut().insert_rgb(vtty::rgb_to_u32(r, g, b));
                self.pen.apply_flags(SgrFlags::BOLD, true).with_underline_color(Some(id))
            }
            // Any other run of single-code params: apply in order. Colon
            // sub-parameters and extended colors (`38`/`48`/`58`) bail.
            _ => {
                if sep != 0 {
                    return None;
                }
                let mut pen = self.pen;
                for code in params {
                    match code {
                        // Reset, including the `;`-empty sentinel.
                        0 | -2 => pen = Attrs::DEFAULT,
                        // The `:`-empty sentinel is a no-op.
                        -1 => {}
                        1 => pen = pen.apply_flags(SgrFlags::BOLD, true),
                        2 => pen = pen.apply_flags(SgrFlags::FAINT, true),
                        3 => pen = pen.apply_flags(SgrFlags::ITALIC, true),
                        4 => pen = pen.with_underline_style(UnderlineStyle::Single),
                        5 => pen = pen.apply_flags(SgrFlags::BLINK, true),
                        6 => pen = pen.apply_flags(SgrFlags::BLINK_RAPID, true),
                        7 => pen = pen.apply_flags(SgrFlags::INVERSE, true),
                        8 => pen = pen.apply_flags(SgrFlags::INVISIBLE, true),
                        9 => pen = pen.apply_flags(SgrFlags::STRIKETHROUGH, true),
                        21 => pen = pen.with_underline_style(UnderlineStyle::Double),
                        22 => pen = pen.apply_flags(SgrFlags::BOLD.union(SgrFlags::FAINT), false),
                        23 => pen = pen.apply_flags(SgrFlags::ITALIC, false),
                        24 => pen = pen.apply_flags(SgrFlags::UNDERLINE, false),
                        25 => {
                            pen = pen
                                .apply_flags(SgrFlags::BLINK.union(SgrFlags::BLINK_RAPID), false);
                        }
                        27 => pen = pen.apply_flags(SgrFlags::INVERSE, false),
                        28 => pen = pen.apply_flags(SgrFlags::INVISIBLE, false),
                        29 => pen = pen.apply_flags(SgrFlags::STRIKETHROUGH, false),
                        39 => pen = pen.with_fg(DEFAULT_FG_ID),
                        49 => pen = pen.with_bg(DEFAULT_BG_ID),
                        53 => pen = pen.apply_flags(SgrFlags::OVERLINE, true),
                        55 => pen = pen.apply_flags(SgrFlags::OVERLINE, false),
                        59 => pen = pen.with_underline_color(None),
                        c @ (30..=37) => pen = pen.with_fg(ColorId((c - 30) as u16)),
                        c @ (40..=47) => pen = pen.with_bg(ColorId((c - 40) as u16)),
                        c @ (90..=97) => pen = pen.with_fg(ColorId((c - 82) as u16)),
                        c @ (100..=107) => pen = pen.with_bg(ColorId((c - 92) as u16)),
                        _ => return None,
                    }
                }
                pen
            }
        };
        Some(pen)
    }

    /// Places a decoded kitty image at the cursor, advancing past it unless
    /// the command asked otherwise.
    #[cfg(feature = "kitty")]
    pub(crate) fn place_kitty_image(&mut self, img: &jetfish_image::kitty::KittyImage) {
        let ctx = jetfish_image::ImageCtx {
            cursor_col: self.cursor.x + 1,
            cursor_row: self.cursor.y.saturating_sub(self.viewport_start()) + 1,
            screen_start: self.viewport_start(),
        };
        let Some(image) = jetfish_image::kitty::place_kitty(img, ctx) else {
            return;
        };
        let cell = self.shared.cell.max(glam::USizeVec2::ONE);
        let cols = (image.size.x as usize).div_ceil(cell.x);
        let rows = (image.size.y as usize).div_ceil(cell.y);
        self.buf.place_image(image);
        self.bump_content();
        if !img.meta.cursor_move {
            return;
        }
        self.set_cursor(self.cursor.x + cols, self.cursor.y + rows.saturating_sub(1));
    }

    /// Decodes and places an iTerm2 inline image at the cursor.
    #[cfg(feature = "iterm2")]
    pub(crate) fn place_iterm2_image(&mut self, img: &jetfish_image::iterm2::Iterm2Image) {
        let ctx = jetfish_image::ImageCtx {
            cursor_col: self.cursor.x + 1,
            cursor_row: self.cursor.y.saturating_sub(self.viewport_start()) + 1,
            screen_start: self.viewport_start(),
        };
        let Some(image) = jetfish_image::iterm2::place(img, ctx) else {
            return;
        };
        let cell = self.shared.cell.max(glam::USizeVec2::ONE);
        let cols = (image.size.x as usize).div_ceil(cell.x);
        let rows = (image.size.y as usize).div_ceil(cell.y);
        self.buf.place_image(image);
        self.bump_content();
        if img.do_not_move_cursor {
            return;
        }
        self.set_cursor(self.cursor.x + cols, self.cursor.y + rows.saturating_sub(1));
    }
}

impl Perform for CellScreen {
    fn print(&mut self, c: char) {
        print::Print.print(self, c);
    }

    fn print_bytes(&mut self, s: &[u8]) {
        print::Print.print_bytes(self, s);
    }

    /// Prints a batch of non-ASCII code points.
    fn print_codepoints(&mut self, codepoints: &[u32]) {
        print::Print.print_codepoints(self, codepoints);
    }

    /// Performs the fused `print_bytes` + bare `\n`, the raw-`LF` streaming hot
    /// path.
    fn print_line(&mut self, s: &[u8]) {
        self.print_line_impl(s, false);
    }

    /// Performs the fused `print_bytes` + `\r` + `\n`, the opost/PTY streaming hot
    /// path.
    fn print_crlf_line(&mut self, s: &[u8]) {
        self.print_line_impl(s, true);
    }

    /// Performs the fused `CSI … m` + printable run. The default splits it back
    /// into `csi_dispatch` + `print_bytes`; applying the `SGR` inline skips the
    /// `csi_dispatch` dispatch, the `final_byte`/grapheme checks for a stream
    /// of no-op resets.
    fn print_sgr(&mut self, params: &[i32], bytes: &[u8]) {
        // Only empty-pending takes the direct path; buffered text flushes first.
        if self.pending.is_empty()
            && let Some(pen) = self.compute_sgr_pen(params, 0)
        {
            self.pen = pen;
        } else {
            self.csi_dispatch(params, 0, &[], b'm');
        }
        self.print_bytes(bytes);
    }

    fn execute(&mut self, b: u8) {
        self.close_grapheme();
        print::Print.execute(self, b);
        // C0 controls, `LF`/`CR`/`BS`/`DEL`/`HT`/`...` are grapheme-breaking.
        self.set_zwj_open(false);
    }

    fn csi_dispatch(&mut self, params: &[i32], sep: u16, ints: &[u8], final_byte: u8) {
        // Decode the poll-relevant sequences here; the poll consumes them once
        // per drain, skipping a second raw-byte scan.
        if ints == b"?" {
            self.shared.poll_signals |= match (params, final_byte) {
                ([1000], b'l') => PollSignals::SAW_TUI_EXIT,
                ([2026], b'h' | b'l') => PollSignals::SAW_SYNC,
                _ => PollSignals::empty(),
            };
        }
        let grapheme_open = self.grapheme_open();
        // Close the grapheme before the `CSI` only when it was open.
        if grapheme_open {
            self.close_grapheme();
        }
        // With no buffered text, the direct fast paths apply without flush.
        if self.pending.is_empty() {
            match final_byte {
                b'H' | b'f' if ints.is_empty() => {
                    let mut pos = CursorPos::new(csi_param_0(params, 1), csi_param_0(params, 0));
                    // `DECOM` normalization is the rare case: defer the full CsiCtx
                    // construction to it, the common path only needs the origin bit.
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
                b'm' if ints.is_empty() => {
                    if self.direct_sgr(params, sep, grapheme_open) {
                        return;
                    }
                    // A complex `SGR` shape falls through to the general path.
                }
                b'A' | b'k' | b'B' | b'e' | b'C' | b'a' | b'D' | b'j' if ints.is_empty() => {
                    let n = csi_param_1(params, 0);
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
                    // A single private/public mode takes the same shape as
                    // `dispatch_csi`, minus the flush and context.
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
                        params.first().copied().unwrap_or(0).clamp(0, 255) as u8,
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
            // `REP` already re-opened the grapheme; keep that.
            return;
        }
        // `SGR` (`m`) and `DECSTBM` (`r`) are non-breaking, so restore the
        // grapheme they closed; `REP` (`b`) returned above.
        let non_breaking = matches!(final_byte, b'm' | b'r');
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

    fn put_slice(&mut self, _bytes: &[u8]) {
        // `DCS` payloads append in bulk.
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        self.shared.image.push_slice(_bytes);
    }

    fn unhook(&mut self) {
        dcs::Dcs.dcs_unhook(self);
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], bell_terminated: bool) {
        let [code, body @ ..] = params else {
            self.close_grapheme();
            OscHandler.osc(self, params, bell_terminated);
            self.set_zwj_open(false);
            return;
        };
        let code = *code;
        // Extension hooks claim first; the common OSC shapes skip the parse.
        if code == b"7501" && self.route_osc_7501(params) {
            return;
        }
        self.close_grapheme();
        // With no buffered text, the direct fast paths apply without the flush.
        if self.pending.is_empty() {
            match code {
                // Direct title, `OSC 0/1/2`.
                b"0" | b"1" | b"2" if let Some(v) = body.first() => {
                    self.set_title(CompactString::from_utf8_lossy(v));
                    self.set_zwj_open(false);
                    return;
                }
                // Direct clipboard copy, `OSC 52;c/p/s;base64`, permissive policy.
                b"52"
                    if matches!(body.first().copied(), Some(b"c" | b"p" | b"s"))
                        && let Some(payload) = body.get(1)
                        && *payload != b"?"
                        && matches!(self.osc_policy(), Osc52::OnlyCopy | Osc52::CopyPaste) =>
                {
                    self.set_clipboard(payload);
                    self.set_zwj_open(false);
                    return;
                }
                // Direct iTerm2 image, `OSC 1337;File=...`.
                #[cfg(feature = "iterm2")]
                b"1337" => {
                    if let Some(img) = jetfish_image::iterm2::parse(body) {
                        self.place_iterm2_image(&img);
                    }
                    self.set_zwj_open(false);
                    return;
                }
                _ => {}
            }
        }
        OscHandler.osc(self, params, bell_terminated);
        self.set_zwj_open(false);
    }
}

/// Stores the `OSC 7501` report. `osc_dispatch` routes it before
/// the built-in handler.
impl PerformProgramStatus for CellScreen {
    fn program_status(&mut self, status: ProgramStatus) {
        self.set_program_status(status);
    }
}
