// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays the consolidated TUI protocol fixtures and pins the host replies.

use std::fmt::Write as _;

use jetfish_cell::{CellScreen, TerminalInfo};
use jetfish_geometry::Grid;
use jetfish_shell::TermInput;

const COLS: usize = 80;
const ROWS: usize = 24;

/// The pinned identity for the `XTVERSION`/`XTGETTCAP` replies. The real
/// default embeds `CARGO_PKG_VERSION`, which would churn every snapshot on
/// each release.
const IDENTITY: TerminalInfo = TerminalInfo::new("jetfish", "0.0.0", "test");

/// Fixtures this suite covers, one directory per research target.
const FIXTURES: &[&str] = &[
    "bandwhich",
    "bottom",
    "gitui",
    "crush",
    "glow",
    "ftxui",
    "lazygit",
    "rich",
    "gum",
    "vhs",
    "ratatui",
    "pi",
    "termbench",
    "vtebench",
];

fn dump(screen: &mut CellScreen) -> String {
    let mut out = String::new();
    // Terminal mode state after the session
    let _ = writeln!(
        out,
        "alt={} cursor_visible={} paste={} focus={} mouse={:#06x} sync={} kitty={:#04x} in_band_resize={}",
        screen.is_alt(),
        screen.cursor_visible(),
        screen.bracketed_paste(),
        screen.report_focus(true).is_some(),
        screen.mouse_mode(),
        screen.synchronized_output_active(),
        screen.keyboard_flags(),
        screen.in_band_resize(),
    );
    // Host replies the queries produced, escaped, in order
    jetfish_replay::dump_reply(&mut out, screen);
    out
}

#[test]
fn tui_protocol() {
    for name in FIXTURES {
        let dir = jetfish_replay::app_dir(name);
        let path = dir.join("protocol.stdout");
        let bytes = std::fs::read(&path).unwrap();

        let mut screen = CellScreen::with_info(Grid::new(COLS, 0), IDENTITY);
        screen.set_rows(ROWS);
        screen.set_cell_size(9, 18);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, &bytes);
        screen.flush();

        let got = dump(&mut screen);
        let snapshot_path = dir.join("protocol.snapshot");
        if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !snapshot_path.exists() {
            std::fs::write(&snapshot_path, &got).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&snapshot_path).unwrap();
        assert_eq!(got, expected, "{name} protocol snapshot diverged (run UPDATE_SNAPSHOTS=1)");
    }
}
