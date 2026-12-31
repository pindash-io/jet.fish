// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Dispatch shims from [`vtty::Perform`] to [`Apply`].
//!
//! `CSI`/`ESC`/`OSC` are screen-agnostic. Print and `DCS` stay screen-specific.

use alloc::vec::Vec;

use crate::command::{Command, Csi, CsiCtx, Esc, Osc, Osc52, Query};
use crate::commands::Apply;

/// A single escape-sequence family's worth of the [`vtty::Perform`] surface.
pub trait Handler<S: Apply + ?Sized> {
    /// Printable character.
    fn print(&mut self, _s: &mut S, _c: char) {}

    /// Run of printable bytes.
    fn print_bytes(&mut self, _s: &mut S, _bytes: &[u8]) {}

    /// C0 control byte.
    fn execute(&mut self, _s: &mut S, _b: u8) {}

    /// `CSI` sequence, `ESC [ ... final`.
    fn csi(&mut self, _s: &mut S, _params: &[i32], _sep: u16, _ints: &[u8], _final_byte: u8) {}

    /// `ESC` sequence, `ESC ... final`.
    fn esc(&mut self, _s: &mut S, _ints: &[u8], _byte: u8) {}

    /// `DCS` sequence began, `ESC P ...`.
    fn dcs_hook(&mut self, _s: &mut S, _params: &[i32], _ints: &[u8], _final_byte: u8) {}

    /// One `DCS` payload byte.
    fn dcs_put(&mut self, _s: &mut S, _byte: u8) {}

    /// `DCS` sequence ended, `st`.
    fn dcs_unhook(&mut self, _s: &mut S) {}

    /// `OSC` sequence ended, `ESC ] ... BEL` or `st`.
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

/// A 1-based `CSI` param, decoded 1-based, the default is 1.
#[must_use]
#[inline]
pub fn csi_param_1(params: &[i32], idx: usize) -> usize {
    params.get(idx).copied().unwrap_or(1).max(1) as usize
}

/// A 1-based `CSI` param, decoded 0-based, the default 1 maps to 0.
#[must_use]
#[inline]
pub fn csi_param_0(params: &[i32], idx: usize) -> usize {
    csi_param_1(params, idx) - 1
}

/// Decodes and applies an `OSC`, `ESC ]` command.
///
/// Uses the given clipboard policy.
#[inline]
pub fn dispatch_osc<S: Apply + ?Sized>(s: &mut S, params: &[&[u8]], osc52: Osc52) {
    let Some(cmd) = Osc::parse(params, osc52) else {
        return;
    };
    s.apply(cmd);
}

/// Decodes and applies an `ESC`, `ESC x` command.
#[inline]
pub fn dispatch_esc<S: Apply + ?Sized>(s: &mut S, ints: &[u8], byte: u8) {
    let Some(cmd) = Esc::parse(ints, byte) else {
        return;
    };
    s.apply(cmd);
}

/// Decodes and applies a `CSI`, `ESC [` command against the given [`CsiCtx`].
#[inline]
pub fn dispatch_csi<S: Apply + ?Sized>(
    s: &mut S,
    params: &[i32],
    sep: u16,
    ints: &[u8],
    final_byte: u8,
    ctx: CsiCtx,
) {
    let Some(cmd) = Csi::parse(params, sep, ints, final_byte, ctx) else {
        return;
    };
    s.apply(cmd);
}

/// Classifies a `DCS`/APC hook as a query.
///
/// `Some(true)` for `XTGETTCAP`, `DCS + q`, hex payload, `Some(false)` for
/// `DECRQSS`, `DCS $ q`, `None` otherwise.
#[must_use]
#[inline]
pub fn dcs_query_kind(ints: &[u8], final_byte: u8) -> Option<bool> {
    (final_byte == b'q' && (ints.contains(&b'$') || ints.contains(&b'+')))
        .then(|| ints.contains(&b'+'))
}

/// Decodes a buffered `DECRQSS` / `XTGETTCAP` payload and apply the query.
#[inline]
pub fn apply_dcs_query<S: Apply + ?Sized>(s: &mut S, payload: Vec<u8>, hex: bool) {
    let query = if hex {
        Query::Termcap(jetfish_protocol::hex_decode(&payload))
    } else {
        Query::Setting(payload)
    };
    s.apply(Command::Query(query));
}
