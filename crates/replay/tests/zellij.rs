// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays zellij's startup-query burst and pins the host replies.

use std::fmt::Write as _;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use jetfish_shell::TermInput;

const COLS: usize = 80;
const ROWS: usize = 24;

fn dump(screen: &mut CellScreen) -> String {
    let mut out = String::new();
    // Terminal mode state after the session
    let _ = writeln!(
        out,
        "alt={} cursor_visible={} paste={} focus={} mouse={:#06x} sync={} kitty={:#04x} theme_tracking={}",
        screen.is_alt(),
        screen.cursor_visible(),
        screen.bracketed_paste(),
        screen.report_focus(true).is_some(),
        screen.mouse_mode(),
        screen.synchronized_output_active(),
        screen.keyboard_flags(),
        screen.color_scheme_updates(),
    );
    // Host replies zellij's startup queries produced (escaped, in order)
    jetfish_replay::dump_reply(&mut out, screen);
    out
}

#[test]
fn zellij_startup_query() {
    let path = jetfish_replay::fixture_dir("apps", "zellij").join("protocol.stdout");
    let bytes = std::fs::read(&path).unwrap();

    let mut screen = CellScreen::new(Grid::new(COLS, 0));
    screen.set_rows(ROWS);
    screen.set_cell_size(9, 18);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, &bytes);
    screen.flush();

    let got = dump(&mut screen);
    let snapshot_path = jetfish_replay::fixture_dir("apps", "zellij").join("protocol.snapshot");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !snapshot_path.exists() {
        std::fs::write(&snapshot_path, &got).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&snapshot_path).unwrap();
    assert_eq!(
        got, expected,
        "zellij protocol snapshot diverged (run UPDATE_SNAPSHOTS=1)"
    );
}
