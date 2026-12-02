// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replays captured fzf sessions.

use std::fmt::Write as _;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const COLS: usize = 80;
const ROWS: usize = 24;

/// Dump the visible viewport into a stable, diff-friendly string. Wide chars
/// are annotated `{col}:w=2`; non-default attributes are annotated per cell.
fn dump(screen: &CellScreen) -> String {
    let mut out = String::new();
    let lines = &screen.lines;
    let start = lines.len().saturating_sub(ROWS);
    for (r, line) in lines.iter().skip(start).enumerate() {
        let mut text = String::new();
        let mut notes = Vec::new();
        let mut col = 0_usize;
        let cells = line.visible_cells(&screen.text, screen.offset);
        for cell in &cells {
            let w = cell.width() as usize;
            let attrs = cell.attrs(screen.styles.slice());
            text.push(if cell.ch() == '\0' { ' ' } else { cell.ch() });
            for _ in 1..w {
                text.push(' ');
            }
            if w > 1 {
                notes.push(format!("{col}:w={w}"));
            }
            if attrs.fg() != vtty::DEFAULT_FG_ID
                || attrs.bg() != vtty::DEFAULT_BG_ID
                || attrs.bold()
                || attrs.italic()
                || attrs.underline()
                || attrs.inverse()
                || attrs.dim()
            {
                let mut note = format!("{col}:");
                if attrs.fg() != vtty::DEFAULT_FG_ID {
                    let _ = write!(note, "fg={:?},", attrs.fg());
                }
                if attrs.bg() != vtty::DEFAULT_BG_ID {
                    let _ = write!(note, "bg={:?},", attrs.bg());
                }
                if attrs.bold() {
                    note.push_str("B,");
                }
                if attrs.italic() {
                    note.push_str("I,");
                }
                if attrs.underline() {
                    note.push_str("U,");
                }
                if attrs.inverse() {
                    note.push_str("V,");
                }
                if attrs.dim() {
                    note.push_str("D,");
                }
                note.pop();
                notes.push(note);
            }
            col += w;
        }
        let _ = write!(out, "r{r} {text:?}");
        if !notes.is_empty() {
            let _ = write!(out, "  [{}]", notes.join(" "));
        }
        out.push('\n');
    }
    out
}

#[test]
fn fzf_session() {
    let path = jetfish_replay::fixture_dir("apps", "fzf").join("session.stdout");
    let bytes = std::fs::read(&path).unwrap();

    let mut screen = CellScreen::new(Grid::new(COLS, 0));
    screen.set_rows(ROWS);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, &bytes);
    screen.flush();

    let got = dump(&screen);
    let snapshot_path = jetfish_replay::fixture_dir("apps", "fzf").join("session.snapshot");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !snapshot_path.exists() {
        std::fs::write(&snapshot_path, &got).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&snapshot_path).unwrap();
    assert_eq!(
        got, expected,
        "fzf session snapshot diverged (run UPDATE_SNAPSHOTS=1)"
    );
}

/// fzf's `▌` (U+258C) pointer survives the alt-screen replay: 10 items, 10
/// pointers. The selected item's pointer is bold + colored + highlighted;
/// the others are plain.
#[test]
fn fzf_thumb_pointer_preserved() {
    let path = jetfish_replay::fixture_dir("apps", "fzf").join("thumb.session.stdout");
    let mut bytes = std::fs::read(&path).unwrap();
    // Stop before the final `?1049l` so the alt screen is still active.
    if let Some(pos) = bytes.windows(8).position(|w| w == b"\x1b[?1049l") {
        bytes.truncate(pos);
    }

    let mut screen = CellScreen::new(Grid::new(COLS, 0));
    screen.set_rows(ROWS);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, &bytes);
    screen.flush();
    assert!(
        screen.is_alt(),
        "thumb session must still be in the alt screen"
    );

    // Collect the `▌` pointers as (row, col, attrs), one per item row.
    let mut pointers = Vec::new();
    for r in 0..screen.lines.len() {
        let cells = screen.lines[r].visible_cells(&screen.text, screen.offset);
        if let Some((col, cell)) = cells.iter().enumerate().find(|(_, c)| c.ch() == '▌') {
            pointers.push((r, col, cell.attrs(screen.styles.slice())));
        }
    }
    assert_eq!(pointers.len(), 10, "one `▌` pointer per item");

    // The selected item is the first pointer row (reverse layout): bold +
    // colored fg + highlighted bg. The rest are plain (no bold, no bg).
    let (_, sel_col, sel_attrs) = pointers[0];
    assert!(sel_attrs.bold(), "selected item's pointer must be bold");
    assert_ne!(
        sel_attrs.fg(),
        vtty::DEFAULT_FG_ID,
        "selected pointer must have a colored foreground"
    );
    assert_ne!(
        sel_attrs.bg(),
        vtty::DEFAULT_BG_ID,
        "selected pointer must sit on the highlighted row"
    );
    for &(r, col, attrs) in &pointers[1..] {
        assert!(
            !attrs.bold(),
            "non-selected pointer at r{r} must not be bold"
        );
        assert_ne!(
            attrs.fg(),
            vtty::DEFAULT_FG_ID,
            "non-selected pointer at r{r} must keep its colored foreground"
        );
        assert_eq!(
            col, sel_col,
            "non-selected pointer at r{r} must stay in the pointer gutter"
        );
    }
}

/// fzf's `▌` pointer follows the selection: after a Down arrow the selected
/// pointer becomes bold + highlighted, the previous turns plain, and the
/// cursor lands back on the prompt.
#[test]
fn fzf_move_session_keeps_pointer_and_cursor() {
    let path = jetfish_replay::fixture_dir("apps", "fzf").join("move.session.stdout");
    let mut bytes = std::fs::read(&path).unwrap();
    if let Some(pos) = bytes.windows(8).position(|w| w == b"\x1b[?1049l") {
        bytes.truncate(pos);
    }

    let mut screen = CellScreen::new(Grid::new(COLS, 0));
    screen.set_rows(ROWS);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, &bytes);
    screen.flush();
    assert!(
        screen.is_alt(),
        "move session must still be in the alt screen"
    );

    // The hardware cursor rests on the prompt (row 1, after "> ") and stays
    // visible.
    assert_eq!(screen.cursor_row(), 1, "cursor must return to the prompt");
    assert_eq!(screen.cursor_col(), 4, "cursor sits after the prompt");
    assert!(screen.cursor_visible(), "cursor must stay visible");

    // The pointer moved from "one" (row 3) to "two" (row 4): row 4's pointer
    // is now bold, row 3's is plain.
    let mut selected = None;
    let mut plain = 0_usize;
    for r in 0..screen.lines.len() {
        let cells = screen.lines[r].visible_cells(&screen.text, screen.offset);
        let Some((col, cell)) = cells.iter().enumerate().find(|(_, c)| c.ch() == '▌') else {
            continue;
        };
        assert_eq!(col, 2, "pointer must stay in the pointer gutter at r{r}");
        let attrs = cell.attrs(screen.styles.slice());
        if attrs.bold() {
            assert!(selected.is_none(), "exactly one selected pointer");
            selected = Some(r);
        } else {
            plain += 1;
        }
    }
    assert_eq!(selected, Some(4), "the Down arrow must select \"two\"");
    assert_eq!(plain, 4, "the other four items keep a plain pointer");
}
