// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Engine integration bits the layout reads: the OSC 7 working directory.

use super::*;

/// OSC 7 cwd reaches the engine contract as a resolved filesystem path
/// (the `file://host` URI is stripped and the path percent-decoded).
#[test]
fn engine_cwd_resolves_osc7_uri() {
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(3);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b]7;file://host/home/alice%20dev\x1b\\");
    let term = test_term(state, U16Vec2::new(80, 3), glam::Vec2::new(9.0, 18.0), true);
    assert_eq!(
        term.cwd().as_deref(),
        Some(std::path::Path::new("/home/alice dev"))
    );
}

/// With no OSC 7 yet, the engine contract reports no cwd (the spawn layer
/// falls back to `$home`).
#[test]
fn engine_cwd_is_none_without_osc7() {
    let state = CellScreen::new(Grid::new(80, 0));
    let term = test_term(state, U16Vec2::new(80, 3), glam::Vec2::new(9.0, 18.0), true);
    assert_eq!(term.cwd(), None);
}
