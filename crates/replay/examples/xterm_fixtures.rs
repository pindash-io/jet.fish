// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! xterm.js escape-sequence conformance runner.
//!
//! Runs the `.in` fixtures vendored under `assets/fixtures/conformance/xterm` through the
//! the cell screen and compares the 80x25 viewport against the `.text` expected
//! output.
//!
//! The fixture directory is taken from `XTERM_FIXTURES_DIR`, defaulting to the
//! bundled `assets/fixtures/conformance/xterm`. Skip files mirror the xterm.js harness's
//! `SKIP_FILES` (documented deviations).
//!
//! Run:
//!   cargo run -p `jetfish_replay` --example `xterm_fixtures`

use std::path::{Path, PathBuf};

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

/// Fixtures the xterm.js harness itself skips (documented deviations).
const SKIP: &[&str] = &[
    "t0103-reverse_wrap.in", // DEC 45 reverse wrap: xterm.js deviates; we implement
    // the vtdn.dev unconditional semantics (see
    // reverse_wrap_basic test), which differs from
    // xterm's scrollback+linewrapped interaction
    "t0504-vim.in", // `script(1)` recording of a vim session
];

fn fixtures_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("XTERM_FIXTURES_DIR") {
        return PathBuf::from(dir);
    }
    // Bundled copy at the workspace root (assets/fixtures).
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(jetfish_replay::fixture_dir("conformance", "xterm"))
}

/// Render the visible viewport (25 rows), right-trimmed per line, matching
/// xterm.js `terminalToString` (which always emits `rows` lines).
fn render_viewport(screen: &CellScreen) -> String {
    let start = screen.lines.len().saturating_sub(25);
    let mut out = String::new();
    let mut count = 0;
    for line in screen.lines.iter().skip(start) {
        out.push_str(line.text(&screen.text, screen.offset).trim_end());
        out.push('\n');
        count += 1;
    }
    while count < 25 {
        out.push('\n');
        count += 1;
    }
    out
}

/// The xterm.js expected comparison.
///
/// Right-trim every line, join with `\n`.
fn right_trimmed(raw: &str) -> String {
    raw.split('\n')
        .map(|l| l.trim_end_matches([' ', '\t', '\r']))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The xterm.js harness writes fixtures through a PTY whose `OPOST / ONLCR`
/// termios flag maps `\n` → `\r\n` (except after an explicit `\r`). Replicate
/// that translation before feeding the bytes to the screen.
fn onlcr(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 16);
    let mut prev_cr = false;
    for &b in bytes {
        if b == b'\n' && !prev_cr {
            out.push(b'\r');
        }
        out.push(b);
        prev_cr = b == b'\r';
    }
    out
}

fn run_file(path: &Path) -> Result<(), String> {
    let input = std::fs::read(path).map_err(|e| e.to_string())?;
    let input = onlcr(&input);
    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(25);
    let mut parser = vtty::Parser::new();
    for chunk in input.chunks(4096) {
        parser.advance(&mut screen, chunk);
    }
    screen.flush();
    let actual = render_viewport(&screen);

    let expected_path = path.with_extension("text");
    let expected_raw = std::fs::read_to_string(&expected_path).map_err(|e| e.to_string())?;
    let expected = right_trimmed(&expected_raw);

    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "mismatch\n--- actual ({} lines) ---\n{actual}\n--- expected ({} lines) ---\n{expected}",
            actual.lines().count(),
            expected.lines().count()
        ))
    }
}

fn main() {
    let dir = fixtures_dir();
    if !dir.is_dir() {
        println!(
            "fixtures dir not found: {} (set XTERM_FIXTURES_DIR)",
            dir.display()
        );
        std::process::exit(2);
    }

    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("read fixtures dir")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "in"))
        .collect();
    files.sort();

    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let mut failures = Vec::new();

    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if SKIP.contains(&name.as_str()) {
            skipped += 1;
            continue;
        }
        match run_file(&path) {
            Ok(()) => {
                passed += 1;
                println!("PASS {name}");
            }
            Err(msg) => {
                failed += 1;
                failures.push(name.clone());
                println!("FAIL {name}\n{msg}");
            }
        }
    }

    println!("\n=== xterm.js fixtures: {passed} passed, {failed} failed, {skipped} skipped ===");
    if !failures.is_empty() {
        println!("failed: {}", failures.join(", "));
        std::process::exit(1);
    }
}
