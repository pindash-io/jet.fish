// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Unit tests for the cell-storage screen ([`CellScreen`]).
//!
//! Conformance fixtures, cursor movement, SGR, and scrollback.

use glam::UVec2;

use jetfish_engine::CellPoint;
use vtty::{ColorId, Parser};

use super::*;

/// A fresh screen with `rows` rows (the common `new` + `set_rows` pair).
fn screen(cols: usize, rows: usize) -> CellScreen {
    let mut s = CellScreen::new(Grid::new(cols, 0));
    s.set_rows(rows);
    s
}

fn parse(input: &[u8], cols: usize) -> CellScreen {
    let mut screen = CellScreen::new(Grid::new(cols, 0));
    let mut parser = Parser::new();
    parser.advance(&mut screen, input);
    screen.flush();
    screen
}

/// Resolves a palette id to RGB in a test (engine defaults are 0/0).
fn resolve(s: &CellScreen, id: ColorId) -> u32 {
    s.active_palette().resolve(id, 0, 0)
}

/// Feed more bytes into an existing screen (the incremental half of
/// [`parse`]).
fn send(s: &mut CellScreen, input: &[u8]) {
    let mut parser = Parser::new();
    parser.advance(s, input);
    s.flush();
}

/// Feed several byte chunks with one flush at the end.
///
/// Preserves the parser's cross-chunk buffering (a sequence split across
/// chunks).
fn send_all(s: &mut CellScreen, chunks: &[&[u8]]) {
    let mut parser = Parser::new();
    for chunk in chunks {
        parser.advance(s, chunk);
    }
    s.flush();
}

/// A fresh unbounded screen + parser, for tests that drive multiple `advance`
/// calls with assertions in between (the manual half of [`parse`]).
fn fresh(cols: usize) -> (CellScreen, Parser) {
    (CellScreen::new(Grid::new(cols, 0)), Parser::new())
}

mod alt;
mod cursor;
mod erase;
mod grapheme;
mod image;
mod modes;
mod osc;
mod prop;
mod query;
mod reflow;
mod region;
mod scrollback;
mod selection;
mod shell;
mod simd_straddle;
mod style;
