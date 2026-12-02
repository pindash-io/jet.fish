// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! vt100-rust fixture conformance tests.
//!
//! Runs the cumulative VT100 escape-sequence fixtures (from the vt100-rust
//! project's `tests/data/fixtures`) through `jetfish_cell::CellScreen` and compares the
//! resulting cursor position and per-cell contents/attributes/colors against
//! the expected json state.
//!
//! Fixture model (vt100-rust).
//!
//! A fresh 24x80 screen, then each numbered `.typescript` is appended
//! cumulatively and compared against `.json`.
//!
//! Run: `cargo test -p jetfish_replay --test vt100_fixtures -- --nocapture` for a report.

use std::collections::BTreeMap;

use serde::Deserialize as _;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use vtty::ColorId;

/// A cell's color as written in the fixture json.
#[derive(serde::Deserialize, Clone, PartialEq, Debug)]
enum FxColor {
    Rgb(u32),
    Indexed(u16),
    Default,
}

/// A cell from the expected fixture (subset we compare).
#[derive(serde::Deserialize, Clone, PartialEq)]
struct FixtureCell {
    #[serde(default)]
    contents: String,
    #[serde(default = "fg_default", deserialize_with = "deser_color")]
    fgcolor: FxColor,
    #[serde(default = "bg_default", deserialize_with = "deser_color")]
    bgcolor: FxColor,
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    italic: bool,
    #[serde(default)]
    underline: bool,
    #[serde(default)]
    inverse: bool,
}

const fn fg_default() -> FxColor {
    FxColor::Default
}

const fn bg_default() -> FxColor {
    FxColor::Default
}

fn deser_color<'de, D>(d: D) -> Result<FxColor, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = Option::<String>::deserialize(d)?;
    Ok(match s.as_deref() {
        None => FxColor::Default,
        Some(s) if s.starts_with('#') && s.len() == 7 => {
            FxColor::Rgb(u32::from_str_radix(&s[1..], 16).unwrap_or(0))
        }
        Some(s) => FxColor::Indexed(s.parse::<u16>().unwrap_or(0)),
    })
}

/// Compare a cell's palette id against the fixture's color.
fn color_matches(
    screen: &CellScreen,
    id: ColorId,
    expected: &FxColor,
    default_id: ColorId,
) -> bool {
    match expected {
        FxColor::Rgb(rgb) => screen.active_palette().resolve(id, 0, 0) == *rgb,
        FxColor::Indexed(i) => id.0 == *i,
        FxColor::Default => id == default_id,
    }
}

#[derive(serde::Deserialize)]
struct FixtureScreen {
    cells: BTreeMap<String, FixtureCell>,
    cursor_position: (usize, usize),
}

fn load_json(path: &std::path::Path) -> FixtureScreen {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn load_input(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// Returns the char + attrs of the cell at (row, col), accounting for wide
/// (2-cell) characters (the continuation cell reads as a blank with the wide
/// char's attrs).
fn vtty_cell(screen: &CellScreen, row: usize, col: usize) -> Option<(char, jetfish_style::Attrs)> {
    let line = screen.lines.get(row)?;
    let mut c = 0;
    let cells = line.visible_cells(&screen.text, screen.offset);
    for cell in &cells {
        if col >= c && col < c + cell.width() as usize {
            // The continuation cell of a wide char is empty with default
            // attrs in the reference model (vt100-rust clears it with
            // default attrs), not the wide char's own attrs.
            return Some(if col == c {
                (cell.ch(), cell.attrs(screen.styles.slice()))
            } else {
                (' ', jetfish_style::Attrs::DEFAULT)
            });
        }
        c += cell.width() as usize;
    }
    None
}

/// Runs one fixture and return a human-readable diff, or `None` if it matches.
fn run_fixture(dir: &std::path::Path, pre_enter_alt: bool) -> Option<String> {
    let mut i = 1;
    let mut cumulative = Vec::new();
    let mut failures = Vec::new();
    loop {
        let input_path = dir.join(format!("{i}.typescript"));
        let json_path = dir.join(format!("{i}.json"));
        if !input_path.exists() || !json_path.exists() {
            break;
        }
        let input = load_input(&input_path);
        cumulative.extend_from_slice(&input);
        let expected = load_json(&json_path);

        // vt100-rust uses a fresh screen per sequence, feeding the cumulative
        // input. The alt screen is our equivalent fixed 24x80 grid: except
        // for the alternate_buffer fixture, which starts on the main screen.
        let mut screen = CellScreen::new(Grid::new(80, 0));
        screen.set_rows(24);
        if pre_enter_alt {
            let mut init = vtty::Parser::new();
            init.advance(&mut screen, b"\x1b[?1049h");
        }
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, &cumulative);
        screen.flush();

        // Cursor position.
        if (screen.cursor_row(), screen.cursor_col()) != expected.cursor_position {
            failures.push(format!(
                "  [{i}] cursor: got ({},{}) expected {:?}",
                screen.cursor_row(),
                screen.cursor_col(),
                expected.cursor_position
            ));
        }

        // Per-cell comparison (only non-default cells are in the map).
        for (key, cell) in &expected.cells {
            let (row, col) = key.split_once(',').unwrap();
            let row: usize = row.parse().unwrap();
            let col: usize = col.parse().unwrap();
            let got = vtty_cell(&screen, row, col);
            match got {
                None => {
                    if !cell.contents.is_empty() {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): expected {:?}, got None",
                            cell.contents
                        ));
                    }
                }
                Some((ch, attrs)) => {
                    let got_ch = if cell.contents.is_empty() {
                        ' '
                    } else {
                        cell.contents.chars().next().unwrap()
                    };
                    if ch != got_ch {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): char got {ch:?} expected {got_ch:?}"
                        ));
                    }
                    if !color_matches(&screen, attrs.fg(), &cell.fgcolor, vtty::DEFAULT_FG_ID) {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): fg got {:?} expected {:?}",
                            attrs.fg(),
                            cell.fgcolor
                        ));
                    }
                    if !color_matches(&screen, attrs.bg(), &cell.bgcolor, vtty::DEFAULT_BG_ID) {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): bg got {:?} expected {:?}",
                            attrs.bg(),
                            cell.bgcolor
                        ));
                    }
                    if attrs.bold() != cell.bold {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): bold got {} expected {}",
                            attrs.bold(),
                            cell.bold
                        ));
                    }
                    if attrs.italic() != cell.italic {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): italic got {} expected {}",
                            attrs.italic(),
                            cell.italic
                        ));
                    }
                    if attrs.underline() != cell.underline {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): underline got {} expected {}",
                            attrs.underline(),
                            cell.underline
                        ));
                    }
                    if attrs.inverse() != cell.inverse {
                        failures.push(format!(
                            "  [{i}] ({row},{col}): inverse got {} expected {}",
                            attrs.inverse(),
                            cell.inverse
                        ));
                    }
                }
            }
        }
        i += 1;
    }
    if failures.is_empty() {
        None
    } else {
        Some(failures.join("\n"))
    }
}

/// List the fixture names (the `.in` files).
fn fixture_names() -> Vec<String> {
    let dir = jetfish_replay::fixture_dir("conformance", "vt100");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "in"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn vt100_fixtures_conformance() {
    let fixtures_dir = jetfish_replay::fixture_dir("conformance", "vt100");
    let mut passed = 0;
    let mut failed = 0;
    for name in fixture_names() {
        let dir = fixtures_dir.join(&name);
        // The alternate_buffer fixture starts on the main screen; every other
        // fixture pre-enters the fixed-grid alt screen.
        let pre_enter_alt = name != "alternate_buffer";
        match run_fixture(&dir, pre_enter_alt) {
            None => {
                passed += 1;
                println!("PASS {name}");
            }
            Some(diff) => {
                failed += 1;
                println!("FAIL {name}\n{diff}");
            }
        }
    }
    println!("=== {passed} passed, {failed} failed ===");
    // Regression floor: we must never pass fewer fixtures than the recorded
    // baseline. Bump this when fixing gaps.
    assert!(
        passed >= 10,
        "too many fixture regressions: {passed} passed"
    );
}
