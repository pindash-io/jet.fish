// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared terminal-query reply byte strings and formatters.

use alloc::string::String;

use compact_str::CompactString;
use glam::USizeVec2;
use jetfish_color::{Defaults, Palette};
use jetfish_geometry::Grid;
use jetfish_style::Style;
use vtty::{
    ColorId, CursorStyle, DEFAULT_BG_ID, DEFAULT_FG_ID, SgrFlags, TermFlags, UnderlineStyle,
    format_seq, push_seq,
};

use crate::command::{DefaultColor, Query};

/// The screen-specific values a query reply needs.
///
/// Pre-computed by the screen before calling [`QueryContext::query_reply`].
#[derive(Debug)]
pub struct QueryContext {
    /// The 1-based `(row, col)` for `DSR` / extended cursor position.
    pub cursor: USizeVec2,
    /// The terminal grid size in cells, `.x` = cols, `.y` = rows.
    pub grid: Grid,
    /// The terminal cell size in whole pixels, `.x` = width, `.y` = height.
    pub cell: USizeVec2,
    /// The `CSI >4m` modify-other-keys mode.
    pub modify_other_keys: u8,
    /// The active kitty keyboard flags, `CSI ?u`.
    pub keyboard_flags: u8,
    /// The detected color scheme, 1 dark / 2 light.
    pub color_scheme: u8,
    /// The resolved default fg/bg/cursor, raw 0xRRGGBBAA for `OSC 10/11/12`.
    pub defaults: Defaults,
    /// The terminal name for the `XTVERSION` reply.
    pub terminal_name: &'static str,
    /// The terminal version for the `XTVERSION` reply.
    pub terminal_version: &'static str,
}

impl QueryContext {
    /// Formats a query reply.
    ///
    /// `None` for the payload-carrying queries the screens decode with their
    /// own state.
    #[must_use]
    pub fn query_reply(&self, q: &Query, palette: &Palette) -> Option<CompactString> {
        let s: CompactString = match q {
            Query::DeviceStatus(5) => CompactString::from("\x1b[0n"),
            Query::DeviceStatus(6) => cursor_position_report(self.cursor.x, self.cursor.y),
            Query::DeviceStatus(_) => return None,
            Query::ExtendedCursorPosition => {
                extended_cursor_position_report(self.cursor.x, self.cursor.y)
            }
            Query::DeviceAttrs(level) => match level {
                2 => vtty::Reply::da2(0, 136, 0),
                3 => vtty::Reply::da3(&[0, 0, 0, 0]),
                // VT525 + the extensions jet.fish actually implements.
                // 4 Sixel, 6 selective erase, `DECSCA`, 21 horizontal scroll,
                // `DECSLRM`, 22 ANSI color.
                _ => vtty::Reply::da1(&[65, 4, 6, 21, 22]),
            },
            Query::Version => vtty::Reply::xtversion(self.terminal_name, self.terminal_version),
            Query::ModifyOtherKeys => modify_other_keys_report(self.modify_other_keys),
            Query::KittyKeyboard => kitty_keyboard_report(self.keyboard_flags),
            Query::WindowSize { reply_code } => {
                let grid = self.grid.max(USizeVec2::ONE);
                let cell = self.cell.max(USizeVec2::ONE);
                let size = match reply_code {
                    8 => grid,
                    6 => cell,
                    _ => grid * cell,
                };
                window_size_report(*reply_code, size.y, size.x)
            }
            Query::WindowPosition => CompactString::from("\x1b[3;0;0t"),
            Query::WindowState => CompactString::from("\x1b[1t"),
            Query::DefaultColor(target) => {
                let (code, rgb) = match target {
                    DefaultColor::Foreground => (10, self.defaults.fg),
                    DefaultColor::Background => (11, self.defaults.bg),
                    DefaultColor::Cursor => (12, self.defaults.cursor),
                };
                vtty::format_osc_color_reply(code, rgb)
            }
            &Query::PaletteColor(i) => {
                let rgb = palette.get(ColorId::from(i)).unwrap_or(0);
                vtty::format_osc_palette_reply(i, rgb)
            }
            Query::ColorScheme => color_scheme_report(self.color_scheme),
            Query::Mode { .. }
            | Query::Setting(_)
            | Query::Termcap(_)
            | Query::Clipboard(_)
            | Query::ChecksumRect { .. } => return None,
        };
        Some(s)
    }
}

/// Formats a cursor-position report, `DSR` 6, `CSI r;c R` from 1-based coords.
#[must_use]
#[inline]
fn cursor_position_report(row: usize, col: usize) -> CompactString {
    format_seq!("\x1b[", row, ';', col, 'R')
}

/// Formats an extended cursor-position report, `DECXCPR`, `CSI ? r;c R`.
#[must_use]
#[inline]
fn extended_cursor_position_report(row: usize, col: usize) -> CompactString {
    format_seq!("\x1b[?", row, ';', col, 'R')
}

/// Formats the modify-other-keys report, `CSI >4;mode m`.
#[must_use]
#[inline]
fn modify_other_keys_report(mode: u8) -> CompactString {
    format_seq!("\x1b[>4;", mode, 'm')
}

/// Formats the kitty keyboard flags report, `CSI ?flags u`.
#[must_use]
#[inline]
fn kitty_keyboard_report(flags: u8) -> CompactString {
    format_seq!("\x1b[?", flags, 'u')
}

/// Formats the `XTCOLORMOD` color-scheme report, `CSI ?997;scheme n`.
#[must_use]
#[inline]
pub fn color_scheme_report(scheme: u8) -> CompactString {
    format_seq!("\x1b[?997;", scheme, 'n')
}

/// Formats the `XTREPORTCOLORS` reply, `CSI #R` with the color-stack depth.
#[must_use]
#[inline]
pub fn color_stack_report(depth: usize) -> CompactString {
    format_seq!("\x1b[", depth, "#R")
}

/// `DECRQM` status value.
///
/// - `0` = not recognized.
/// - `1` = set.
/// - `2` = reset.
#[must_use]
#[inline]
pub const fn decrqm_status(mode: TermFlags, set: bool) -> u8 {
    match (mode.is_empty(), set) {
        (true, _) => 0,      // not recognized
        (false, true) => 1,  // set
        (false, false) => 2, // reset
    }
}

/// Returns `true` if the mode is one xterm recognizes but can never set.
///
/// `DECRQM` reports it as permanently reset, `Pm = 4`.
#[must_use]
#[inline]
pub const fn is_permanently_reset(code: i32, private: bool) -> bool {
    if private {
        // `DECHCCM`, horizontal cursor coupling is a no-op in modern terminals.
        return code == 60;
    }
    // Permanently-reset DEC private modes.
    //   1  Guarded Area Transfer Mode (`DECGATM`)
    //   5  Status Report Transfer Mode (`DECSRTM`)
    //   7  Vertical Editing Mode (`DECVEM`)
    //   10 Horizontal Editing Mode (`DECHEM`)
    //   11 Position Unit Mode (`DECPUM`)
    //   13 Format Effector Action (`DECFEAM`)
    //   14 Format Effector Transfer (`DECFET`)
    //   15 Multiple Area Transfer (`DECMAT`)
    //   16 Transfer Termination (`DECTTM`)
    //   17 Selected Area Transfer (`DECSAT`)
    //   18 Tab Stop Mode
    //   19 Editing Boundary Mode
    matches!(code, 1 | 5 | 7 | 10 | 11 | 13 | 14 | 15 | 16 | 17 | 18 | 19)
}

/// The active `SGR` as a canonical sequence, `DECRQSS` `m` reply.
#[must_use]
#[inline]
pub fn decrqss_sgr(style: Style, palette: &[u32]) -> CompactString {
    let mut reply = CompactString::default();
    match style.underline_style {
        UnderlineStyle::None => {}
        UnderlineStyle::Single => reply.push_str("4"),
        UnderlineStyle::Double => reply.push_str("4:2"),
        UnderlineStyle::Curly => reply.push_str("4:3"),
        UnderlineStyle::Dotted => reply.push_str("4:4"),
        UnderlineStyle::Dashed => reply.push_str("4:5"),
        _ => {}
    }
    // The remaining flags, in `SGR`-code order.
    for (flag, code) in [
        (SgrFlags::BOLD, ";1"),
        (SgrFlags::FAINT, ";2"),
        (SgrFlags::ITALIC, ";3"),
        (SgrFlags::BLINK, ";5"),
        (SgrFlags::INVERSE, ";7"),
        (SgrFlags::INVISIBLE, ";8"),
        (SgrFlags::STRIKETHROUGH, ";9"),
        (SgrFlags::OVERLINE, ";53"),
    ] {
        if style.flags.contains(flag) {
            reply.push_str(code);
        }
    }
    // Colors, omitting the default fg/bg so the reply stays minimal.
    push_sgr_color(&mut reply, 38, style.fg, DEFAULT_FG_ID, palette);
    push_sgr_color(&mut reply, 48, style.bg, DEFAULT_BG_ID, palette);
    if let Some(color) = style.underline_color {
        push_color_code(&mut reply, 58, color, palette);
    }
    if reply.is_empty() {
        reply.push('0');
    } else if reply.starts_with(';') {
        // The underline style is the opener, no separator; without it the
        // first flag's `;` must not lead.
        reply = CompactString::from(&reply[1..]);
    }
    reply.push('m');
    reply
}

/// Appends one `SGR` color code, skipping the default.
fn push_sgr_color(
    s: &mut CompactString,
    code: u8,
    id: ColorId,
    default_id: ColorId,
    palette: &[u32],
) {
    if id == default_id {
        return;
    }
    push_color_code(s, code, id, palette);
}

/// Appends the color half of an `SGR` color code.
///
/// `{base}8;5;n` or `{base}8;2;r;g;b`.
fn push_color_code(s: &mut CompactString, code: u8, id: ColorId, palette: &[u32]) {
    if id.0 <= 255 {
        push_seq!(s, ';', code, ";5;", id.0);
        return;
    }
    if let Some(rgb) = palette.get(id.0 as usize).copied() {
        let [r, g, b] = vtty::u32_to_array(rgb);
        push_seq!(s, ';', code, ";2;", r, ';', g, ';', b);
    }
}

/// Formats the cursor shape and blink, `DECRQSS` ` q` reply.
#[must_use]
#[inline]
pub fn decrqss_cursor_style(style: CursorStyle, blink: bool) -> CompactString {
    format_seq!("", style.to_decscusr(blink), " q")
}

/// Formats the `DECRQSS` `t` reply.
///
/// The tab stops as 1-based columns joined by `;`.
#[must_use]
#[inline]
pub fn decrqss_tab_stops(mut stops: impl Iterator<Item = usize>) -> CompactString {
    let mut out = CompactString::default();
    if let Some(c) = stops.next() {
        push_seq!(&mut out, c + 1);
    }
    for c in stops {
        push_seq!(&mut out, ';', c + 1);
    }
    out.push('t');
    out
}

/// Formats a window-size report, `CSI {code};{rows};{cols} t`.
#[must_use]
#[inline]
fn window_size_report(code: u8, rows: usize, cols: usize) -> CompactString {
    format_seq!("\x1b[", code, ';', rows, ';', cols, 't')
}

/// Formats a `DEC 2048` in-band resize report.
///
/// `CSI 48;lines;cols;pixel_lines;pixel_cols t`.
#[must_use]
#[inline]
pub fn in_band_resize_report(rows: u32, cols: u32, pixel_h: u32, pixel_w: u32) -> CompactString {
    format_seq!("\x1b[48;", rows, ';', cols, ';', pixel_h, ';', pixel_w, 't')
}

/// Formats a `DECRQCRA` checksum report, `DCS {id}!~{checksum} st`.
#[must_use]
#[inline]
fn decrcra_reply(id: i32, checksum: u32) -> CompactString {
    format_seq!(
        "\x1bP",
        id,
        "!~",
        vtty::const_hex::encode_upper((checksum as u16).to_be_bytes()),
        "\x1b\\",
    )
}

/// Computes and formats a `DECRQCRA` report.
#[must_use]
#[inline]
pub fn decrcra_reply_for(
    grid: Grid,
    id: i32,
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
    mut row_text: impl FnMut(usize) -> Option<String>,
) -> CompactString {
    let (top, left, bottom, right) =
        jetfish_geometry::clamp_rect_to_page(top, left, bottom, right, grid.x, grid.y);
    let checksum = jetfish_protocol::decrcra_checksum(
        &mut row_text,
        top.saturating_sub(1),
        left.saturating_sub(1),
        bottom.saturating_sub(1),
        right.saturating_sub(1),
    );
    decrcra_reply(id, checksum)
}

/// Formats an `XTGETTCAP` reply for a queried capability.
#[must_use]
#[inline]
pub fn termcap_reply(
    cap: &[u8],
    cols: usize,
    rows: usize,
    terminal_name: &str,
    os_name: &str,
) -> CompactString {
    vtty::Reply::termcap(
        cap,
        cols.max(1),
        rows.max(1),
        terminal_name.as_bytes(),
        os_name.as_bytes(),
    )
}
