// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `CSI`, `ESC [` decoder.
//!
//! Shared, screen-agnostic.

use jetfish_geometry::{CursorPos, Grid, Margins, ScrollRegion};
use smallvec::SmallVec;
use vtty::{Event, TermFlags};

use super::codec::{DecodeSeq, EncodeSeq, Encoded};
use super::{Command, Move, Query, Sgr, WindowCommand};

/// The defensive cap on `REP`, `CSI Ps b`.
///
/// A single sequence must not drive millions of writes.
const MAX_REPEAT: usize = 10_000;

/// The screen context the `CSI` decoder needs to normalize coordinates.
#[derive(Clone, Copy, Debug, Default)]
pub struct CsiCtx {
    /// The grid dimensions, `x` = cols, `y` = rows.
    pub size: Grid,
    /// The scroll region, `x` = top, `y` = bottom, origin-mode-relative.
    pub scroll: ScrollRegion,
    /// The left/right margins, `x` = left, `y` = right, origin-mode-relative.
    pub margin: Margins,
    /// `DECOM` origin mode.
    ///
    /// Positions are relative to `scroll.x` / `margin.x`.
    pub decom: bool,
}

/// A raw `CSI` dispatch, `ESC [ ...`.
#[derive(Debug)]
pub struct Csi<'a> {
    /// The `CSI` parameter values.
    pub params: &'a [i32],
    /// Bit `i` is set when parameter `i` was followed by a colon.
    pub sep: u16,
    /// The intermediate bytes, `?`, `>`, `=`, `"`, ` `, `$`, ....
    pub ints: &'a [u8],
    /// The final byte.
    pub final_byte: u8,
    /// The decode context, grid size / scroll region / origin mode.
    pub ctx: CsiCtx,
}

impl Csi<'_> {
    /// Builds a `CSI` sequence.
    ///
    /// `ESC [ prefix params suffix final`.
    pub(super) fn build(
        prefix: Option<&[u8]>,
        params: &[i32],
        suffix: Option<&[u8]>,
        final_byte: u8,
    ) -> Encoded {
        Self::build_with_sep(prefix, params, 0, suffix, final_byte)
    }

    /// Builds a `CSI` sequence with a colon-separator bitfield.
    ///
    /// `sep` bit `i` = parameter `i` followed by a colon.
    fn build_with_sep(
        prefix: Option<&[u8]>,
        params: &[i32],
        sep: u16,
        suffix: Option<&[u8]>,
        final_byte: u8,
    ) -> Encoded {
        let mut ints = SmallVec::<u8, 2>::new();
        if let Some(p) = prefix {
            ints.extend_from_slice_copy(p);
        }
        if let Some(s) = suffix {
            ints.extend_from_slice_copy(s);
        }
        Csi { params, sep, ints: &ints, final_byte, ctx: CsiCtx::default() }.encode()
    }
}

impl DecodeSeq for Csi<'_> {
    fn decode(self) -> Option<Command> {
        Self::parse(self.params, self.sep, self.ints, self.final_byte, self.ctx)
    }
}

impl EncodeSeq for Csi<'_> {
    fn encode(self) -> Encoded {
        let mut intermediates = SmallVec::new();
        intermediates.extend_from_slice_copy(self.ints);
        let mut out = Encoded::new();
        Event::CsiDispatch {
            params: SmallVec::from(self.params),
            sep: self.sep,
            intermediates,
            final_byte: self.final_byte,
        }
        .write_bytes(&mut out);
        out
    }
}

impl Csi<'_> {
    /// Decodes a `CSI`, `ESC [` sequence into a [`Command`].
    ///
    /// `None` for unhandled/ignored sequences.
    #[must_use]
    pub fn parse(
        params: &[i32],
        sep: u16,
        ints: &[u8],
        final_byte: u8,
        ctx: CsiCtx,
    ) -> Option<Command> {
        // The private marker, `?` is always the first intermediate byte when
        // present; a scalar `first()` check is cheaper than `[u8]::contains`,
        // which dispatches to simd memchr even for empty/1-byte slices.
        let int = ints.first().copied();
        let private = int == Some(b'?');
        let p0 = params.first().copied().unwrap_or(0);
        let p = |i: usize, def: i32| params.get(i).copied().unwrap_or(def);
        let n = |i: usize| p(i, 1).max(1) as usize;
        let rows = ctx.size.y.max(1) as i32;
        let cols = ctx.size.x.max(1) as i32;
        // `$` marks the DEC rectangle and query forms. Scanned on demand, the
        // common `CSI 5A`-shaped dispatch never asks.
        let dollar = || int == Some(b'$') || ints.contains(&b'$');

        let cmd = match (final_byte, int) {
            // Cursor position, `CSI` r ; c H, 1-based.
            (b'H' | b'f', _) => {
                // `CUP` position, 0-based `(col, row)`.
                let mut pos =
                    CursorPos::new(p(1, 1).max(1) as usize - 1, p(0, 1).max(1) as usize - 1);
                if ctx.decom {
                    pos = (pos + CursorPos::new(ctx.margin.x, ctx.scroll.x))
                        .min(CursorPos::new(ctx.margin.y, ctx.scroll.y));
                }
                Move::To(pos).into()
            }
            (b'A', Some(b' ')) => Command::ScrollRight(n(0)), // `SR`
            (b'A', _) => Move::Up(n(0)).into(),
            (b'B', _) => Move::Down(n(0)).into(),
            (b'C', _) => Move::Right(n(0)).into(),
            (b'D', _) => Move::Left(n(0)).into(),
            // `CHA` / `HPA`, `CSI Ps G` or `CSI Ps \`, the column is
            // relative to the `DECSLRM` left margin under origin mode and
            // clamps right.
            (b'G' | b'`', _) => {
                let mut col = p(0, 1).max(1) as usize - 1;
                if ctx.decom {
                    col = (col + ctx.margin.x).min(ctx.margin.y);
                }
                Move::Col(col).into()
            }
            (b'd', _) => {
                let mut row = p(0, 1).max(1) as usize - 1;
                if ctx.decom {
                    row = (row + ctx.scroll.x).min(ctx.scroll.y);
                }
                Move::Row(row).into()
            }
            (b'E', _) => Move::NextLine(n(0)).into(), // `CNL`
            (b'F', _) => Move::PrevLine(n(0)).into(), // `CPL`
            (b'a', _) => Move::Right(n(0)).into(),    // `HPR`
            (b'e', _) => Move::Down(n(0)).into(),     // `VPR` (same as `CUD`)
            (b'j', None) => Move::Left(n(0)).into(),  // `HPB`
            (b'k', None) => Move::Up(n(0)).into(),    // `VPB`
            (b'J', Some(b'?')) => Command::SelectiveEraseDisplay(p0 as u8),
            (b'J', _) => Command::EraseDisplay(p0 as u8),
            (b'K', Some(b'?')) => Command::SelectiveEraseLine(p0 as u8),
            (b'K', _) => Command::EraseLine(p0 as u8),
            // Plain `SGR`, no intermediate is the common form. Match it before
            // the two intermediate-carrying variants below.
            (b'm', None) => Command::Sgr(Sgr::new(SmallVec::from(params), sep)),
            // `CSI > ... m` is kitty keyboard, not `SGR`. Only plain `CSI` m.
            (b'm', Some(b'>')) if p0 == 4 => {
                // xterm modifyOtherKeys uses `CSI >4;1m`, format 1,
                // `CSI >4;2m`, format 2, `CSI >4;0m` / `CSI >4m`, off.
                // fish enables it when kitty keyboard is unavailable.
                Command::ModifyOtherKeys(p(1, 0) as u8)
            }
            // `CSI ? 4 m` is the modifyOtherKeys query, xterm, not `SGR`.
            (b'm', Some(b'?')) if p0 == 4 => Query::ModifyOtherKeys.into(),
            (b'm', Some(b'>')) => return None,
            (b'm', _) => Command::Sgr(Sgr::new(SmallVec::from(params), sep)),
            // `DECXCPR`, `CSI ?6n`, extended cursor position with the `?`
            // prefix so ultraviolet can disambiguate it from plain `CPR`.
            (b'n', Some(b'?')) if p0 == 6 => Query::ExtendedCursorPosition.into(),
            (b'n', Some(b'?')) if matches!(p0, 996 | 997) => Query::ColorScheme.into(),
            (b'n', _) => Query::DeviceStatus(p0 as u8).into(),
            // `DA2` answers the no-parameter query only, `CSI > c`, `CSI > 0 c`.
            // xterm reads `Ps` as a selector and ignores anything but 0; tmux
            // probes with `CSI > 1 c` to tell a real terminal from a fake one, so
            // answering it would put the reply in the shell's input.
            (b'c', Some(b'>')) if p0 == 0 => Query::DeviceAttrs(2).into(),
            (b'c', Some(b'>')) => return None,
            (b'c', Some(b'=')) => Query::DeviceAttrs(3).into(),
            // `DA1` for the plain form; a private marker makes it a different,
            // undefined function, so `CSI ? c` stays unanswered.
            (b'c', Some(b'?')) => return None,
            (b'c', _) => Query::DeviceAttrs(1).into(),
            (b'q', Some(b'>')) => Query::Version.into(),
            (b'q', Some(b' ')) => Command::CursorShape(p0),
            (b'q', Some(b'"')) => Command::Decsca(p0 as u8), // `DECSCA`
            // `SCP`, `CSI Ps;Ps sp k`, sets the character path, `ECMA-48` bidi.
            (b'k', Some(b' ')) => {
                let path = p0;
                let update = p(1, 0);
                if path > 2 || update > 2 {
                    return None;
                }
                Command::Scp(path as u8)
            }
            // `XTRESTORE` is `CSI ? Pm r`. `CSI ? Pm u` is accepted too. It is
            // what this decoder shipped with, and nothing else claims it.
            (b'r', Some(b'?')) => {
                if params
                    .iter()
                    .copied()
                    .any(|c| TermFlags::from_any_mode_code(c) != TermFlags::NONE)
                {
                    Command::RestoreModes(params.to_vec())
                } else {
                    return None;
                }
            }
            // `CSI ? Pm u` is `XTRESTORE` when a param maps to a real DEC
            // mode. The param-less `CSI ? u` is the kitty keyboard query.
            (b'u', Some(b'?')) => {
                if params
                    .iter()
                    .copied()
                    .any(|c| TermFlags::from_any_mode_code(c) != TermFlags::NONE)
                {
                    Command::RestoreModes(params.to_vec())
                } else {
                    Query::KittyKeyboard.into()
                }
            }
            // `CSI` = flags ; mode u, kitty progressive enhancement.
            (b'u', Some(b'=')) => {
                Command::KittyKeyboardSet { flags: p0 as u8, mode: p(1, 1) as u8 }
            }
            (b'u', Some(b'>')) => Command::KittyKeyboardPush(p0 as u8),
            (b'u', Some(b'<')) => Command::KittyKeyboardPop(p(0, 1).max(1) as usize),
            // `DECRARA`, `CSI Pt;Pl;Pb;Pr;Ps... $ t`, reverses the bold/
            // underline/blink/reverse attributes in a rectangle.
            (b't', _) if dollar() => {
                let (mask, value) =
                    jetfish_style::rect_attr_mask(params.get(4..).unwrap_or(&[]), false)?;
                let (top, left, bottom, right) = Self::rect(params, 0, rows, cols);
                Command::ChangeRectAttrs { top, left, bottom, right, set: false, mask, value }
            }
            // `XTITLEMODES`, `CSI > Ps t`.
            //
            // - 0 = hex.
            // - 1 = UTF-8.
            // - 2 = unconditional UTF-8.
            (b't', Some(b'>')) if matches!(p0, 0..=2) => Command::SetTitleMode(p0 as u8),
            (b't', _) => Self::window_command(params, rows, cols)?,
            (b'h' | b'l', _) => Self::set_mode(params, private, p0, final_byte == b'h')?,
            // `DECCARA`, `CSI Pt;Pl;Pb;Pr;Ps... $ r`, sets the bold/underline/
            // blink/reverse attributes in a rectangle.
            (b'r', _) if dollar() => {
                let (mask, value) =
                    jetfish_style::rect_attr_mask(params.get(4..).unwrap_or(&[]), true)?;
                let (top, left, bottom, right) = Self::rect(params, 0, rows, cols);
                Command::ChangeRectAttrs { top, left, bottom, right, set: true, mask, value }
            }
            // `DECSTBM`, 1-based inclusive, converted to 0-based. A missing
            // or zero bottom defaults to the full screen, as in xterm.
            (b'r', _) => {
                let top = p(0, 1).max(1) as usize - 1;
                let bottom = p(1, rows);
                let bottom = if bottom <= 0 || bottom > rows { rows } else { bottom } as usize - 1;
                Command::SetScrollRegion { top, bottom }
            }
            (b'X', Some(b'?')) => Command::SelectiveEraseChars(n(0)), // `DECSECH`
            (b'X', _) => Command::EraseChars(n(0)),                   // `ECH`
            (b'P', Some(b'#')) => Command::PushColors,                // `XTPUSHCOLORS`
            (b'Q', Some(b'#')) => Command::PopColors,                 // `XTPOPCOLORS`
            (b'R', Some(b'#')) => Command::ReportColors,              // `XTREPORTCOLORS`
            (b'S', _) => Command::ScrollUp(n(0)),                     // `SU`
            (b'T', _) => Command::ScrollDown(n(0)),                   // `SD`
            (b'@', Some(b' ')) => Command::ScrollLeft(n(0)),          // `SL`
            (b'@', _) => Command::InsertChars(n(0)),                  // `ICH`
            (b'}', Some(b'\'')) => Command::InsertColumns(n(0)),      // `DECIC`
            (b'~', Some(b'\'')) => Command::DeleteColumns(n(0)),      // `DECDC`
            (b'P', _) => Command::DeleteChars(n(0)),                  // `DCH`
            (b'L', _) => Command::InsertLines(n(0)),                  // `IL`
            (b'M', _) => Command::DeleteLines(n(0)),                  // `DL`
            (b'b', _) => Command::Repeat(n(0).min(MAX_REPEAT)),       // `REP`
            (b'I', _) => Command::ForwardTab(n(0)),                   // `CHT`
            (b'Z', _) => Command::BackwardTab(n(0)),                  // `CBT`
            (b'g', _) => Command::TabClear(p0 as u8),                 // `TBC`
            (b'W', Some(b'?')) if p0 == 5 => {
                Command::TabEvery8 // `DECST8C` (`CSI ?5W`)
            }
            (b'W', _) => Command::TabControl(p0 as u8), // `CTC`
            (b's', Some(b'?')) => Command::SaveModes(params.to_vec()), // `XTSAVE`
            // A param-less `CSI s` is ambiguous between `DECSLRM`, full-width reset, when
            // `DECLRMM`, `?69` is on and `SCOSC` save-cursor when off; the screens resolve
            // it in `AnsiSaveCursor`.
            (b's', _) => match params {
                [] => Command::AnsiSaveCursor,
                [pl] => Command::SetLeftRightMargins {
                    left: Some((*pl).max(1) as usize - 1),
                    right: None,
                },
                // `CSI ; Pr s`, empty left; `-2` is the empty-semicolon
                // sentinel.
                [-2, pr, ..] => Command::SetLeftRightMargins {
                    left: None,
                    right: Some((*pr).max(1) as usize - 1),
                },
                [pl, pr, ..] => Command::SetLeftRightMargins {
                    left: Some((*pl).max(1) as usize - 1),
                    right: Some((*pr).max(1) as usize - 1),
                },
            },
            (b'u', _) => Command::RestoreCursor, // ANSI restore cursor
            (b'p', Some(b'!')) => Command::SoftReset, // `DECSTR`
            // `DECRQM`, `CSI ? Ps $ p`, private, or `CSI Ps $ p`, the ANSI form.
            (b'p', _) if dollar() => Query::Mode { param: p0, private }.into(),
            // `DECCRA`, `CSI Pt;Pl;Pb;Pr;Pp $ v`, copies rectangular area.
            (b'v', _) if dollar() => {
                let (top, left, bottom, right) = Self::rect(params, 0, rows, cols);
                Command::CopyRect { top, left, bottom, right, page: p(4, 0) }
            }
            // `DECFRA`, `CSI Pch;Pt;Pl;Pb;Pr $ x`, fills rectangular area.
            (b'x', _) if dollar() => {
                let (top, left, bottom, right) = Self::rect(params, 1, rows, cols);
                Command::FillRect {
                    ch: char::from_u32(p0.max(0) as u32).unwrap_or(' '),
                    top,
                    left,
                    bottom,
                    right,
                }
            }
            // `DECRQCRA`, `CSI Pi;Pg;Pt;Pl;Pb;Pr * y`, checksums a
            // rectangular area. The page number, param 1, is dropped. Both
            // screens are single-page.
            (b'y', Some(b'*')) => {
                let (top, left, bottom, right) = Self::rect(params, 2, rows, cols);
                Query::ChecksumRect { id: p0, top, left, bottom, right }.into()
            }
            // `DECERA`, `CSI Pt;Pl;Pb;Pr $ z`, erases rectangular area.
            (b'z', _) if dollar() => {
                let (top, left, bottom, right) = Self::rect(params, 0, rows, cols);
                Command::EraseRect { top, left, bottom, right }
            }
            _ => return None,
        };
        Some(cmd)
    }

    /// Parses the four 1-based inclusive rectangle coordinates.
    ///
    /// Starts at `params[base]`, clamping each against the grid.
    fn rect(params: &[i32], base: usize, rows: i32, cols: i32) -> (usize, usize, usize, usize) {
        let p = |i: usize, def: i32| params.get(base + i).copied().unwrap_or(def);
        (
            p(0, 1).max(1) as usize,
            p(1, 1).max(1) as usize,
            p(2, rows).max(1) as usize,
            p(3, cols).max(1) as usize,
        )
    }

    /// Decodes `CSI Ps t`, xterm window manipulation.
    fn window_command(params: &[i32], rows: i32, cols: i32) -> Option<Command> {
        let p = |i: usize, def: i32| params.get(i).copied().unwrap_or(def);
        let cmd = match params.first().copied().unwrap_or(0) {
            11 => Query::WindowState.into(),
            13 => Query::WindowPosition.into(),
            14 => Query::WindowSize { reply_code: 4 }.into(),
            15 => Query::WindowSize { reply_code: 5 }.into(),
            16 => Query::WindowSize { reply_code: 6 }.into(),
            18 => Query::WindowSize { reply_code: 8 }.into(),
            22 => WindowCommand::PushTitle.into(),
            23 => WindowCommand::PopTitle.into(),
            8 => WindowCommand::ResizeTextArea {
                rows: p(1, rows).max(1) as usize,
                cols: p(2, cols).max(1) as usize,
            }
            .into(),
            _ => return None,
        };
        Some(cmd)
    }

    /// Decodes `CSI Ps h` / `CSI Ps l` to set or reset DEC modes.
    ///
    /// Includes the multi-mode form and `DEC 1048` cursor save/restore.
    fn set_mode(params: &[i32], private: bool, p0: i32, on: bool) -> Option<Command> {
        if private && p0 == 1048 {
            // `DEC 1048` saves or restores the cursor, keyed by the same `h`/`l`.
            return Some(match on {
                true => Command::SaveCursor,
                false => Command::RestoreCursor,
            });
        }
        match params {
            // Single mode, `?2026h`, the common form, no Vec.
            [code] => {
                let mode = TermFlags::from_mode_code(*code, private);
                (!mode.is_empty()).then_some(Command::SetMode { mode, on })
            }
            // Multi-mode, `?1006;1000h`, htop's ncurses mousemask.
            codes => {
                let modes = SmallVec::from_iter(codes.iter().filter_map(|code| {
                    let m = TermFlags::from_mode_code(*code, private);
                    (!m.is_empty()).then_some(m)
                }));
                match modes.as_ref() {
                    [] => None,
                    [mode] => Some(Command::SetMode { mode: *mode, on }),
                    _ => Some(Command::SetModes { modes, on }),
                }
            }
        }
    }
}
