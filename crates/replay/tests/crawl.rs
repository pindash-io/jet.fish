// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays the vt100 crawl corpus cumulatively.

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn dump(screen: &CellScreen) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "cursor {} {}\n",
        screen.cursor_row(),
        screen.cursor_col()
    ));
    for (r, line) in screen.lines.iter().enumerate() {
        out.push_str(&format!(
            "r{r} {:?}\n",
            line.text(&screen.text, screen.offset).trim_end()
        ));
    }
    out
}

#[test]
fn crawl_frames_cumulatively() {
    let dir = jetfish_replay::fixture_dir("conformance", "vt100/data/crawl");
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(24);
    let mut parser = vtty::Parser::new();
    for i in 1..=100 {
        let bytes = std::fs::read(dir.join(format!("crawl{i}"))).unwrap();
        parser.advance(&mut screen, &bytes);
    }
    screen.flush();

    let got = dump(&screen);
    let snapshot = dir.join("..").join("crawl.snapshot");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !snapshot.exists() {
        std::fs::write(&snapshot, &got).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&snapshot).unwrap();
    assert_eq!(got, expected, "crawl replay diverged");
}
