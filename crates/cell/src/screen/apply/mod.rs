// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `CellScreen::apply`.
//!
//! Executes a decoded [`Command`] against the cell grid.

use alloc::vec::Vec;

use glam::USizeVec2;
use jetfish_color::Palette;
use jetfish_command::{
    Apply, Command, CsiCtx, Move, Osc52, OscCommand, Query, ShellPrompt, WindowCommand,
    resolve_color,
};
use jetfish_geometry::{CursorPos, Margins, TabStops};
use jetfish_line::is_wide_trailer;
use jetfish_log::escape_bytes;
use jetfish_protocol::Hyperlink;
use jetfish_style::{Attrs, Style};
use log::info;
use vtty::{
    ColorId, ColorSpec, CursorStyle, DEFAULT_BG_ID, DEFAULT_FG_ID, Effects, Perform as _,
    SgrEffect, TermFlags,
};

use super::edit::Rect;
use super::{Cell, CellScreen, CellState, Flags, SavedFlags};
use crate::screen::{clamp_col, clamp_row, coerce_cells, erase_full};

mod helpers;

impl Apply for CellScreen {
    fn flush(&mut self) {
        // Delegate to the inherent `flush`, batched text run: grid writes.
        Self::flush(self);
    }

    fn decode_ctx(&self) -> CsiCtx {
        self.csi_ctx()
    }

    fn osc_policy(&self) -> Osc52 {
        self.shared.clipboard.policy
    }

    fn apply_sgr(&mut self, params: &[i32], sep: u16) {
        // A reset is just `pen = default`.
        if matches!(params, [] | [0]) {
            self.pen = Attrs::DEFAULT;
            return;
        }
        // The pen stays in a register for the whole sequence.
        let mut pen = self.pen;
        for e in Effects::new(params, sep) {
            pen = pen_after(self, pen, e);
        }
        self.pen = pen;
    }

    fn apply_effect(&mut self, e: SgrEffect) {
        self.pen = pen_after(self, self.pen, e);
    }

    fn dispatch_move(&mut self, m: Move) {
        self.apply_move(m);
    }

    fn dispatch_erase(&mut self, mode: u8, line: bool, selective: bool) {
        if line {
            self.apply_erase_line(mode, selective);
        } else {
            self.apply_erase_display(mode, selective);
        }
    }

    fn dispatch_mode(&mut self, code: i32, private: bool, on: bool) {
        let mode = TermFlags::from_mode_code(code, private);
        if !mode.is_empty() {
            self.set_mode(mode, on);
        }
    }

    fn move_to(&mut self, pos: CursorPos) {
        let row = self.viewport_row(pos.y);
        self.set_cursor(pos.x, row);
    }

    /// Reads and writes the screen's pen through the raw [`Style`].
    fn style(&self) -> Style {
        self.pen.to_style()
    }

    fn set_style(&mut self, style: Style) {
        self.pen = Attrs::from_style(style);
    }

    fn palette_mut(&mut self) -> &mut Palette {
        self.active_palette_mut()
    }

    fn color_stack_mut(&mut self) -> &mut Vec<(ColorId, ColorId)> {
        &mut self.buf.color_stack
    }

    fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::Move(m) => self.apply_move(m),
            Command::EraseDisplay(mode) => {
                self.apply_erase_display(mode, false);
            }
            Command::EraseLine(mode) => self.apply_erase_line(mode, false),
            Command::SelectiveEraseDisplay(mode) => {
                self.apply_erase_display(mode, true);
            }
            Command::SelectiveEraseLine(mode) => {
                self.apply_erase_line(mode, true);
            }
            Command::Decsca(mode) => self.decsdca = mode.clamp(0, 2),
            Command::Sgr(sgr) => self.sgr(&sgr.params, sgr.sep),
            Command::SetMode { mode, on } => self.set_mode(mode, on),
            Command::SetModes { modes, on } => {
                for mode in modes {
                    self.set_mode(mode, on);
                }
            }
            Command::SaveModes(codes) => {
                for code in codes {
                    let mode = TermFlags::from_any_mode_code(code);
                    if mode == TermFlags::NONE {
                        continue;
                    }
                    let on = self.mode_state(mode);
                    self.saved.modes.set(mode, on);
                    self.saved.mask.insert(mode);
                }
            }
            Command::RestoreModes(codes) => {
                for code in codes {
                    let mode = TermFlags::from_any_mode_code(code);
                    if mode == TermFlags::NONE {
                        continue;
                    }
                    if !self.saved.mask.contains(mode) {
                        continue;
                    }
                    let on = self.saved.modes.contains(mode);
                    self.set_mode(mode, on);
                }
            }
            Command::ScrollUp(n) => self.scroll_up(n),
            Command::ScrollDown(n) => self.scroll_down(n),
            Command::SetScrollRegion { top, bottom } => {
                self.set_scroll_region(top, bottom);
            }
            Command::SetLeftRightMargins { left, right } => {
                self.set_lr_margins(
                    left.unwrap_or(self.buf.margin.x),
                    right.unwrap_or(self.buf.margin.y),
                );
            }
            Command::TabSet => {
                let x = self.cursor.x;
                self.tabs.set(x);
            }
            Command::TabEvery8 => {
                // `DECST8C` resets tabs every 8 columns, with the first stop
                // at 8, never 0.
                self.tabs = TabStops::new(self.shared.grid.x);
            }
            Command::TabClear(mode) => self.tab_clear(mode),
            Command::TabControl(mode) => self.tab_control(mode),
            Command::ForwardTab(n) => self.forward_tab(n),
            Command::BackwardTab(n) => self.backward_tab(n),
            Command::AlignmentTest => self.alignment_test(),
            Command::EraseChars(n) => self.erase_chars(n, false),
            Command::SelectiveEraseChars(n) => self.erase_chars(n, true),
            Command::InsertChars(n) => self.insert_chars(n),
            Command::DeleteChars(n) => self.delete_chars(n),
            Command::InsertLines(n) => self.insert_lines(n),
            Command::DeleteLines(n) => self.delete_lines(n),
            Command::ScrollRight(_) => {
                // `SR`, `CSI Ps sp A` is unimplemented.
            }
            Command::ScrollLeft(_) => {
                // SL, `CSI Ps sp @` is unimplemented.
            }
            Command::InsertColumns(_) => {
                // `DECIC`, `CSI Ps ' }` is unimplemented.
            }
            Command::DeleteColumns(_) => {
                // `DECDC`, `CSI Ps ' ~` is unimplemented.
            }
            // Rectangular ops, `DECSERA` or `DECFRA`. CopyRect stays a no-op,
            // single-page copy.
            Command::EraseRect { top, left, bottom, right } => {
                self.fill_rect(' ', Rect { top, left, bottom, right });
            }
            Command::FillRect { ch, top, left, bottom, right } => {
                self.fill_rect(ch, Rect { top, left, bottom, right });
            }
            Command::CopyRect { .. } => {}
            Command::ChangeRectAttrs { top, left, bottom, right, set, mask, value } => {
                self.apply_rect_attrs(Rect { top, left, bottom, right }, set, mask, value);
            }
            Command::Repeat(n) => self.repeat_char(n),
            Command::SaveCursor => self.save_cursor(),
            // `CSI s` with 0 params saves the cursor when `DECLRMM` is off,
            // and sets `DECSLRM` to the default, full-width margins when on.
            Command::AnsiSaveCursor => {
                if self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN) {
                    self.buf.margin = Margins::new(0, self.shared.grid.x.max(1).saturating_sub(1));
                    self.home_cursor(0);
                } else {
                    self.save_cursor();
                }
            }
            Command::RestoreCursor => self.restore_cursor(),
            Command::PushColors => self.push_colors(),
            Command::PopColors => self.pop_colors(),
            Command::ReportColors => {
                self.reply_color_stack_report();
            }
            Command::SetKeypad(on) => {
                self.buf.flags.set(TermFlags::KEYPAD_KEYS, on);
            }
            Command::CharsetDesignate { g, charset } => {
                self.buf.scs.designate(g, charset);
            }
            Command::LockingShift(g) => {
                self.buf.scs.shift(g);
            }
            Command::Reset => self.reset(),
            Command::SoftReset => self.soft_reset(),
            Command::Query(q) => self.apply_query(q),
            Command::CursorShape(param) => {
                self.apply_cursor_shape(param);
            }
            Command::Osc(OscCommand::CursorShape(param)) => {
                self.buf.cursor_shape = CursorStyle::from_osc(param);
            }
            Command::Osc(OscCommand::MouseCursor(name)) => {
                self.set_mouse_cursor(name);
            }
            Command::Scp(path) => self.char_path = path,
            Command::ModifyOtherKeys(mode) => {
                self.buf.modify_other_keys = mode;
            }
            Command::SetTitleMode(mode) => self.set_title_mode(mode),
            Command::Window(WindowCommand::ResizeTextArea { rows, cols }) => {
                self.request_resize(rows, cols);
            }
            Command::Osc(OscCommand::SetTitle(t)) => self.set_title(t),
            Command::Window(WindowCommand::PushTitle) => self.push_title(),
            Command::Window(WindowCommand::PopTitle) => self.pop_title(),
            Command::Osc(OscCommand::Notify(msg)) => self.notify(msg),
            Command::Osc(OscCommand::Notification(n)) => {
                self.notify_full(n.title, n.body);
            }
            Command::Osc(OscCommand::SetClipboard(c)) => {
                self.set_clipboard(c.as_bytes());
            }
            Command::Osc(OscCommand::SetHyperlink(link)) => {
                self.pen_hyperlink = link.map(|h| self.intern_hyperlink(h));
            }
            Command::Osc(OscCommand::SetCwd(cwd)) => self.cwd = Some(cwd),
            Command::Osc(OscCommand::ShellIntegration(prompt)) => {
                self.apply_shell_integration(prompt);
            }
            Command::Osc(OscCommand::Progress(progress)) => {
                self.buf.apply_progress(progress);
            }
            Command::Osc(OscCommand::SetTabTitle(_)) => {
                // The ConEmu tab title is parsed but not wired.
            }
            Command::Osc(OscCommand::Color(color)) => self.apply_color(color),
            Command::Osc(OscCommand::KittyColor(ops)) => {
                self.apply_kitty_color(&ops);
            }
            Command::KittyKeyboardPush(flags) => {
                self.keyboard.push(flags);
            }
            Command::KittyKeyboardSet { flags, mode } => {
                self.keyboard.set(flags, mode);
            }
            Command::KittyKeyboardPop(n) => {
                for _ in 0..n {
                    self.keyboard.pop();
                }
            }
            #[cfg(feature = "kitty")]
            Command::KittyImage(img) => self.place_kitty_image(&img),
            #[cfg(feature = "iterm2")]
            Command::Iterm2Image(img) => self.place_iterm2_image(&img),
        }
    }
}

/// Returns the pen after applying `e`.
#[inline]
fn pen_after(s: &mut CellScreen, pen: Attrs, e: SgrEffect) -> Attrs {
    match e {
        SgrEffect::Reset => Attrs::DEFAULT,
        SgrEffect::Set(f) => pen.apply_flags(f, true),
        SgrEffect::Clear(f) => pen.apply_flags(f, false),
        SgrEffect::Underline(u) => pen.with_underline_style(u),
        SgrEffect::Fg(spec) => {
            let color = resolve_pen_color(s, spec, DEFAULT_FG_ID);
            pen.with_fg(color)
        }
        SgrEffect::Bg(spec) => {
            let color = resolve_pen_color(s, spec, DEFAULT_BG_ID);
            pen.with_bg(color)
        }
        SgrEffect::UnderlineColor(spec) => {
            let color = resolve_pen_color(s, spec, pen.fg());
            pen.with_underline_color(Some(color))
        }
        SgrEffect::ClearUnderlineColor => pen.with_underline_color(None),
    }
}

/// Resolves a color spec for the pen.
fn resolve_pen_color(s: &mut CellScreen, spec: ColorSpec, default: ColorId) -> ColorId {
    match spec {
        ColorSpec::Rgb(rgb) => s.palette_mut().insert_rgb(rgb),
        _ => resolve_color(spec, default),
    }
}
