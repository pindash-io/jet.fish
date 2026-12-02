// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Screen dumps for diffing and visual inspection.

use std::fmt::Write as _;

use compact_str::CompactString;

use jetfish_cell::CellScreen;
use vtty::{DEFAULT_BG_ID, DEFAULT_FG_ID};

/// Append the queued host reply (or `<none>`) to `out` as a `replies:` block.
pub fn dump_reply(out: &mut String, screen: &mut CellScreen) {
    let _ = writeln!(out, "replies:");
    match screen.take_pending_reply() {
        Some(reply) => {
            let _ = writeln!(out, "  {reply:?}");
        }
        None => {
            let _ = writeln!(out, "  <none>");
        }
    }
}

/// Dump the decoded image (if any) and the non-blank cell rows.
#[must_use]
pub fn dump_image(screen: &CellScreen, rows: usize) -> String {
    let mut out = String::new();
    if let Some(img) = screen.image() {
        let _ = writeln!(
            out,
            "{:?} {}x{} pixels={}",
            img.kind,
            img.size.x,
            img.size.y,
            img.pixels.len()
        );
    }
    let lines = &screen.lines;
    let start = lines.len().saturating_sub(rows);
    for (r, line) in lines.iter().skip(start).enumerate() {
        let text: String = line
            .visible_cells(&screen.text, screen.offset)
            .iter()
            .map(|c| c.ch())
            .collect();
        if !text.trim().is_empty() {
            let _ = writeln!(out, "r{r} {text:?}");
        }
    }
    out
}

/// Dump the viewport into a stable, diff-friendly string.
#[must_use]
pub fn dump(screen: &CellScreen, rows: usize) -> String {
    let mut out = String::new();
    let lines = &screen.lines;
    let start = lines.len().saturating_sub(rows);
    for (r, line) in lines.iter().skip(start).enumerate() {
        let mut text = String::new();
        let mut notes = Vec::new();
        let mut col = 0_usize;
        let m = line.visible_cells(&screen.text, screen.offset);
        for (i, cell) in m.cells.iter().enumerate() {
            let w = cell.width() as usize;
            let attrs = cell.attrs(screen.styles.slice());
            text.push(if cell.ch() == '\0' { ' ' } else { cell.ch() });
            for _ in 1..w {
                text.push(' ');
            }
            if let Some(link) = m.hyperlink(i) {
                notes.push(format!("{col}:link={link}"));
            }
            if attrs.fg() != DEFAULT_FG_ID
                || attrs.bg() != DEFAULT_BG_ID
                || attrs.bold()
                || attrs.italic()
                || attrs.underline()
                || attrs.inverse()
                || attrs.dim()
            {
                let mut note = format!("{col}:");
                if attrs.fg() != DEFAULT_FG_ID {
                    let _ = write!(note, "fg={:?},", attrs.fg());
                }
                if attrs.bg() != DEFAULT_BG_ID {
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
        let _ = write!(out, "r{r} {:?}", text);
        if !notes.is_empty() {
            let _ = write!(out, "  [{}]", notes.join(" "));
        }
        out.push('\n');
    }
    out
}

/// Draw the screen as a plain-text snapshot.
///
/// A cursor header, a summary, then one `rN "text"` line per row.
#[must_use]
pub fn draw(screen: &CellScreen) -> CompactString {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "cursor row={} col={} visible={} shape={:?}",
        screen.cursor_row(),
        screen.cursor_col(),
        screen.cursor_visible(),
        screen.cursor_shape(),
    );
    let _ = writeln!(
        out,
        "lines={} bytes={}",
        screen.line_count(),
        screen.text_bytes(),
    );
    for (r, line) in screen.lines.iter().enumerate() {
        let _ = writeln!(
            out,
            "r{r} {:?}",
            line.text(&screen.text, screen.offset).trim_end()
        );
    }
    out.into()
}

/// Draw the screen with ANSI SGR colors, resolving each cell through the
/// palette.
#[must_use]
pub fn draw_colored(screen: &CellScreen, default_fg: u32, default_bg: u32) -> CompactString {
    let mut out = String::new();
    for line in &screen.lines {
        let cells = line.visible_cells(&screen.text, screen.offset);
        for cell in &cells {
            let fg = screen.resolve_fg(&cell.attrs(screen.styles.slice()), default_fg, default_bg);
            let bg = screen.resolve_bg(&cell.attrs(screen.styles.slice()), default_fg, default_bg);
            let [fr, fg_, fb] = vtty::u32_to_array(fg);
            let [br, bg_, bb] = vtty::u32_to_array(bg);
            let _ = write!(
                out,
                "\x1b[38;2;{fr};{fg_};{fb};48;2;{br};{bg_};{bb}m{}",
                cell.ch()
            );
        }
        out.push_str("\x1b[0m\n");
    }
    out.into()
}
