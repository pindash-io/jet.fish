// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays htop's startup recording (DECCKM + combined mouse enable).

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use vtty::{ColorId, MouseButton};

#[test]
fn htop_startup_enables_input_modes_and_selection() {
    let recording =
        std::fs::read(jetfish_replay::fixture_dir("apps", "htop").join("recording")).unwrap();
    let size: serde_json::Value = serde_json::from_slice(
        &std::fs::read(jetfish_replay::fixture_dir("apps", "htop").join("size.json")).unwrap(),
    )
    .unwrap();
    let cols = usize::try_from(size["columns"].as_u64().unwrap()).unwrap();
    let rows = usize::try_from(size["screen_lines"].as_u64().unwrap()).unwrap();

    let mut screen = CellScreen::new(Grid::new(cols, 0));
    screen.set_rows(rows);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, &recording);
    screen.flush();

    // DECCKM (`CSI ?1h`): htop's `smkx`. Arrows must encode as SS3 while
    // this is on (the `encode_input_key_event` DECCKM bug).
    assert!(screen.application_cursor(), "DECCKM (?1h) must be on");

    // Combined mouse enable (`CSI ?1006;1000h`): htop's `mousemask`. Both
    // modes must apply, so a click produces an SGR report (the sm/rm DECODER
    // dropped the second parameter before the fix).
    assert!(screen.mouse_sgr(), "SGR mouse (?1006) must be on");
    assert_eq!(
        screen
            .encode_mouse(MouseButton::Left, 2, 3, true)
            .as_deref(),
        Some(&b"\x1b[<0;3;4M"[..]),
        "a click must encode an SGR report"
    );

    // htop hides the terminal cursor; its "cursor indicator" is the cyan
    // selection bar drawn by SGR 46.
    assert!(!screen.cursor_visible(), "htop hides the cursor (?25l)");

    // The selection highlight is a cyan (color index 6) background row.
    let has_selection = (0..rows).any(|r| {
        screen
            .visible_cells_at(r)
            .cells
            .iter()
            .any(|c| c.attrs(screen.styles.slice()).bg() == ColorId(6))
    });
    assert!(
        has_selection,
        "the selection highlight (cyan bg) must be rendered"
    );
}
