// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Dispatch shims from [`Perform`] to [`Apply`].
//!
//! `CSI`/`ESC`/`OSC` are screen-agnostic; print and DCS stay screen-specific.

use alloc::vec::Vec;

use jetfish_geometry::CursorPos;

use crate::command::{Command, Csi, CsiCtx, Esc, Move, Osc, Osc52, Query};
use crate::commands::Apply;

/// A 1-based `CSI` param, decoded 0-based (the default 1 maps to 0).
#[inline]
#[must_use]
pub fn csi_param_0(params: &[i32], idx: usize) -> usize {
    params.get(idx).copied().unwrap_or(1).max(1) as usize - 1
}

/// A 1-based `CSI` param, decoded 1-based (the default is 1).
#[inline]
#[must_use]
pub fn csi_param_1(params: &[i32], idx: usize) -> usize {
    params.get(idx).copied().unwrap_or(1).max(1) as usize
}

/// A single escape-sequence family's worth of the [`vtty::Perform`] surface.
pub trait Handler<S: Apply + ?Sized> {
    /// Printable character.
    fn print(&mut self, _s: &mut S, _c: char) {}

    /// Run of printable bytes.
    fn print_bytes(&mut self, _s: &mut S, _bytes: &[u8]) {}

    /// C0 control byte.
    fn execute(&mut self, _s: &mut S, _b: u8) {}

    /// `CSI` sequence (`ESC [ ... final`).
    fn csi(&mut self, _s: &mut S, _params: &[i32], _sep: u16, _ints: &[u8], _final_byte: u8) {}

    /// `ESC` sequence (`ESC ... final`).
    fn esc(&mut self, _s: &mut S, _ints: &[u8], _byte: u8) {}

    /// DCS sequence began (`ESC P ...`).
    fn dcs_hook(&mut self, _s: &mut S, _params: &[i32], _ints: &[u8], _final_byte: u8) {}

    /// One DCS payload byte.
    fn dcs_put(&mut self, _s: &mut S, _byte: u8) {}

    /// DCS sequence ended (`st`).
    fn dcs_unhook(&mut self, _s: &mut S) {}

    /// `OSC` sequence ended (`ESC ] ... BEL`/`st`).
    fn osc(&mut self, _s: &mut S, _params: &[&[u8]], _bell: bool) {}
}

/// A [`vtty::Perform`] shim for `CSI`.
///
/// Flushes buffered text before decoding and applying.
#[derive(Debug)]
pub struct CsiHandler;

impl<S: Apply + ?Sized> Handler<S> for CsiHandler {
    fn csi(&mut self, s: &mut S, params: &[i32], sep: u16, ints: &[u8], final_byte: u8) {
        s.flush();
        dispatch_csi(s, params, sep, ints, final_byte, s.decode_ctx());
    }
}

/// A [`vtty::Perform`] shim for `ESC`.
///
/// Flushes buffered text before decoding and applying.
#[derive(Debug)]
pub struct EscHandler;

impl<S: Apply + ?Sized> Handler<S> for EscHandler {
    fn esc(&mut self, s: &mut S, ints: &[u8], byte: u8) {
        s.flush();
        dispatch_esc(s, ints, byte);
    }
}

/// A [`vtty::Perform`] shim for `OSC`.
///
/// Flushes buffered text before decoding and applying.
#[derive(Debug)]
pub struct OscHandler;

impl<S: Apply + ?Sized> Handler<S> for OscHandler {
    fn osc(&mut self, s: &mut S, params: &[&[u8]], _bell: bool) {
        s.flush();
        dispatch_osc(s, params, s.osc_policy());
    }
}

/// Decodes and applies an `OSC` (`ESC ]`) command.
///
/// Uses the given clipboard policy.
#[inline]
pub fn dispatch_osc<S: Apply + ?Sized>(s: &mut S, params: &[&[u8]], osc52: Osc52) {
    let Some(cmd) = Osc::parse(params, osc52) else {
        return;
    };
    s.apply(cmd);
}

/// Decodes and applies an `ESC` (`ESC x`) command.
#[inline]
pub fn dispatch_esc<S: Apply + ?Sized>(s: &mut S, ints: &[u8], byte: u8) {
    let Some(cmd) = Esc::parse(ints, byte) else {
        return;
    };
    s.apply(cmd);
}

/// Decodes and applies a `CSI` (`ESC [`) command against the given [`CsiCtx`].
#[inline]
pub fn dispatch_csi<S: Apply + ?Sized>(
    s: &mut S,
    params: &[i32],
    sep: u16,
    ints: &[u8],
    final_byte: u8,
    ctx: CsiCtx,
) {
    let first = params.first().copied();

    // Direct relative motion: `CUU`/`CUD`/`CUF`/`CUB` plus the hpr/vpr/hpb/vpb
    // spellings. Takes the 24-byte `Move`, not the whole `Command`. An
    // intermediate changes the meaning (`CSI 1 sp A` is sr, `CSI 1 sp k` is
    // SCP), so this only covers the bare final byte.
    if ints.is_empty() {
        let n = csi_param_1(params, 0);
        match final_byte {
            b'A' | b'k' => {
                s.dispatch_move(Move::Up(n));
                return;
            }
            b'B' | b'e' => {
                s.dispatch_move(Move::Down(n));
                return;
            }
            b'C' | b'a' => {
                s.dispatch_move(Move::Right(n));
                return;
            }
            b'D' | b'j' => {
                s.dispatch_move(Move::Left(n));
                return;
            }
            _ => {}
        }
    }

    // Direct erase: `CSI Ps J` / `CSI Ps K` and their `?` selective forms.
    if matches!(final_byte, b'J' | b'K') {
        let bare = ints.is_empty();
        let selective = ints == *b"?";
        if bare || selective {
            s.dispatch_erase(first.unwrap_or(0).clamp(0, 255) as u8, final_byte == b'K', selective);
            return;
        }
    }

    // Direct single mode: `CSI Ps h` / `CSI Ps l`, including `?2026h`.
    if matches!(final_byte, b'h' | b'l') && ints.len() <= 1 {
        let private = ints == *b"?";
        if (private || ints.is_empty())
            && let [code] = params
            && !(private && *code == 1048)
        {
            s.dispatch_mode(*code, private, final_byte == b'h');
            return;
        }
    }

    match final_byte {
        // Direct `SGR`: plain `m` dominates full-screen TUIs.
        // And not `>4m` / `?4m` are the only `m` forms that need the full parse.
        b'm' if !(matches!(ints.first(), Some(b'>' | b'?')) && first.unwrap_or(0) == 4) => {
            s.apply_sgr(params, sep);
            return;
        }
        // Direct `CUP` (`CSI r ; c H` / `f`): skips the `Command::Move`
        // round-trip, and the `DECOM` normalization matches `Csi::parse`.
        b'H' | b'f' => {
            let mut pos = CursorPos::new(csi_param_0(params, 1), csi_param_0(params, 0));
            if ctx.decom {
                pos = (pos + CursorPos::new(ctx.margin.x, ctx.scroll.x))
                    .min(CursorPos::new(ctx.margin.y, ctx.scroll.y));
            }
            s.move_to(pos);
            return;
        }
        _ => {}
    }
    let Some(cmd) = Csi::parse(params, sep, ints, final_byte, ctx) else {
        return;
    };
    s.apply(cmd);
}

/// Classifies a DCS/APC hook as a query.
///
/// `Some(true)` for XTGETTCAP (`DCS + q`, hex payload), `Some(false)` for
/// DECRQSS (`DCS $ q`), `None` otherwise.
#[must_use]
#[inline]
pub fn dcs_query_kind(ints: &[u8], final_byte: u8) -> Option<bool> {
    (final_byte == b'q' && (ints.contains(&b'$') || ints.contains(&b'+')))
        .then(|| ints.contains(&b'+'))
}

/// Decodes a buffered DECRQSS / XTGETTCAP payload and apply the query.
#[inline]
pub fn apply_dcs_query<S: Apply + ?Sized>(s: &mut S, payload: Vec<u8>, hex: bool) {
    let query = if hex {
        Query::Termcap(jetfish_protocol::hex_decode(&payload))
    } else {
        Query::Setting(payload)
    };
    s.apply(Command::Query(query));
}
