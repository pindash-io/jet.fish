// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

#![allow(missing_docs, reason = "wasm demo bridge")]

use std::fmt::Write as _;

use jetfish_color::{DEFAULT_BG, DEFAULT_FG, base16_palette, color_scheme, generate_256_palette};
use vtty::{ColorId, Parser, SgrFlags};
use vtty_screen::Screen;
use wasm_bindgen::prelude::*;

const COLS: u32 = 80;
const ROWS: u32 = 24;
const SCROLLBACK: usize = 256;

#[wasm_bindgen]
#[derive(Debug)]
pub struct Terminal {
    parser: Parser,
    screen: Screen,
    palette: [u32; 256],
}

#[wasm_bindgen]
impl Terminal {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        let palette = generate_256_palette(&base16_palette(), DEFAULT_BG, DEFAULT_FG, true);
        let mut screen = Screen::new(COLS, ROWS);
        screen.set_max_scrollback(SCROLLBACK);
        Self { parser: Parser::new(), screen, palette }
    }

    /// Sets the color scheme, `1` dark and `2` light, deriving the default
    /// foreground from the background luminance via [`color_scheme`].
    pub fn set_color_scheme(&mut self, scheme: u8) {
        let dark = color_scheme(Some(scheme), DEFAULT_BG) == 1;
        let (fg, bg) = if dark { (0xffff_ffff, 0x0000_00ff) } else { (DEFAULT_FG, DEFAULT_BG) };
        self.screen.set_default_colors(fg, bg);
    }

    pub fn feed(&mut self, text: &str) {
        let text = text.replace('\n', "\r\n");
        self.parser.advance(&mut self.screen, text.as_bytes());
    }

    pub fn clear(&mut self) {
        self.parser = Parser::new();
        self.screen.reset();
    }

    pub fn resize(&mut self, cols: u32, rows: u32) {
        self.screen.resize(cols, rows);
        let end = (0..self.screen.rows()).rev().find(|&row| {
            (0..self.screen.cols())
                .any(|col| self.screen.cell(row, col).is_some_and(|c| !c.is_blank()))
        });
        if let Some(row) = end {
            let target = (row + 1).min(self.screen.rows() - 1);
            self.feed(&format!("\x1b[{};1H", target + 1));
        }
    }

    pub fn set_theme(&mut self, fg: u32, bg: u32, red: u32, green: u32, blue: u32) {
        let yellow = vtty::blend_faint(red, green);
        let magenta = vtty::blend_faint(red, blue);
        let cyan = vtty::blend_faint(green, blue);
        let gray = vtty::blend_faint(bg, fg);
        let bright = |c: u32| vtty::blend_faint(c, fg);
        let base16 = [
            bg,
            red,
            green,
            yellow,
            blue,
            magenta,
            cyan,
            fg,
            gray,
            bright(red),
            bright(green),
            bright(yellow),
            bright(blue),
            bright(magenta),
            bright(cyan),
            fg,
        ];
        self.palette = generate_256_palette(&base16, bg, fg, true);
        self.screen.set_palette(base16);
        self.screen.set_default_colors(fg, bg);
    }

    pub fn text(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        for i in 0..self.screen.scrollback_len() {
            if let Some(text) = self.screen.scrollback_text(i) {
                lines.push(text);
            }
        }
        lines.extend(self.screen.lines());
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }

    pub fn render(&self) -> String {
        let bg = self.color_rgb(vtty::DEFAULT_BG_ID).unwrap_or(0);
        let mut html = format!("<pre class=\"term\" style=\"background:#{bg:08x}\">");
        let mut lines: Vec<String> = Vec::new();
        for i in 0..self.screen.scrollback_len() {
            if let Some(cells) = self.screen.scrollback_line(i) {
                lines.push(self.render_cells(cells));
            }
        }
        for row in 0..self.screen.rows() {
            lines.push(self.render_cells(&self.row_cells(row)));
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        html.push_str(&lines.join("\n"));
        html.push_str("</pre>");
        html
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self::new()
    }
}

impl Terminal {
    fn color_rgb(&self, id: ColorId) -> Option<u32> {
        match id.0 {
            0..=255 => Some(self.palette[id.0 as usize]),
            _ => self.screen.color_rgb(id),
        }
    }

    fn span_open(&self, cell: &vtty_screen::Cell) -> String {
        let mut fg = self.color_rgb(cell.fg);
        let mut bg = self.color_rgb(cell.bg);
        if cell.sgr.contains(SgrFlags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let mut s = String::from("<span style=\"");
        if let Some(c) = fg {
            let _ = write!(s, "color:#{c:08x};");
        }
        if let Some(c) = bg {
            let _ = write!(s, "background-color:#{c:08x};");
        }
        if cell.sgr.contains(SgrFlags::BOLD) {
            s.push_str("font-weight:bold;");
        }
        if cell.sgr.contains(SgrFlags::ITALIC) {
            s.push_str("font-style:italic;");
        }
        let mut deco = Vec::new();
        if cell.sgr.contains(SgrFlags::UNDERLINE) {
            deco.push("underline");
        }
        if cell.sgr.contains(SgrFlags::STRIKETHROUGH) {
            deco.push("line-through");
        }
        if !deco.is_empty() {
            let _ = write!(s, "text-decoration:{};", deco.join(" "));
        }
        s.push_str("\">");
        s
    }

    fn row_cells(&self, row: u32) -> Vec<vtty_screen::Cell> {
        (0..self.screen.cols()).filter_map(|col| self.screen.cell(row, col).copied()).collect()
    }

    fn render_cells(&self, cells: &[vtty_screen::Cell]) -> String {
        let mut out = String::new();
        let mut prev: Option<(SgrFlags, ColorId, ColorId)> = None;
        let mut last = cells.len();
        while last > 0 && cells[last - 1].is_blank() {
            last -= 1;
        }
        for cell in &cells[..last] {
            if cell.is_continuation() {
                continue;
            }
            let state = (cell.sgr, cell.fg, cell.bg);
            if prev != Some(state) {
                if prev.is_some() {
                    out.push_str("</span>");
                }
                out.push_str(&self.span_open(cell));
                prev = Some(state);
            }
            out.push_str(&escape_char(cell.ch));
            for &mark in cell.marks() {
                out.push_str(&escape_char(mark));
            }
        }
        if prev.is_some() {
            out.push_str("</span>");
        }
        out
    }
}

fn escape_char(c: char) -> String {
    match c {
        '&' => "&amp;".to_string(),
        '<' => "&lt;".to_string(),
        '>' => "&gt;".to_string(),
        _ => c.to_string(),
    }
}
