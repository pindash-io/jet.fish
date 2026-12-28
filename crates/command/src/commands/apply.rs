// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The [`Apply`] target contract: a screen executes decoded commands.

use alloc::vec::Vec;

use jetfish_color::Palette;
use jetfish_geometry::CursorPos;
use jetfish_style::Style;
use smallvec::SmallVec;
use vtty::{ColorId, DEFAULT_BG_ID, DEFAULT_FG_ID, SgrEffect, TermFlags};

use crate::command::{Command, CsiCtx, Move, Osc52, Sgr, resolve_spec};

/// The target that executes a semantic command.
pub trait Apply {
    /// Applies one decoded command.
    fn apply(&mut self, cmd: Command);

    /// Flushes any buffered printable run.
    fn flush(&mut self) {}

    /// Returns the `CSI` decode context.
    fn decode_ctx(&self) -> CsiCtx;

    /// Returns the `OSC 52` clipboard access policy used when decoding `OSC 52`.
    fn osc_policy(&self) -> Osc52;

    /// Dispatches `SGR` directly for the `CSI ... m` hot path.
    fn apply_sgr(&mut self, params: &[i32], sep: u16) {
        self.apply(Command::Sgr(Sgr::new(SmallVec::from(params), sep)));
    }

    /// Takes the 24-byte [`Move`] instead of the whole [`Command`].
    fn dispatch_move(&mut self, m: Move) {
        self.apply(Command::Move(m));
    }

    /// Takes the mode byte and line/display flag instead of the [`Command`].
    fn dispatch_erase(&mut self, mode: u8, line: bool, selective: bool) {
        self.apply(match (line, selective) {
            (false, false) => Command::EraseDisplay(mode),
            (true, false) => Command::EraseLine(mode),
            (false, true) => Command::SelectiveEraseDisplay(mode),
            (true, true) => Command::SelectiveEraseLine(mode),
        });
    }

    /// Dispatches a mode directly for the single-mode form.
    fn dispatch_mode(&mut self, code: i32, private: bool, on: bool) {
        let mode = TermFlags::from_mode_code(code, private);
        if mode.is_empty() {
            return;
        }
        self.apply(Command::SetMode { mode, on });
    }

    /// Dispatches `CUP` directly for the `CSI r ; c H` hot path.
    fn move_to(&mut self, pos: CursorPos) {
        self.apply(Command::Move(Move::To(pos)));
    }

    /// Applies one parsed `SGR` effect to the screen's style state.
    fn apply_effect(&mut self, e: SgrEffect) {
        if matches!(e, SgrEffect::Reset) {
            // Reset discards the current style entirely. Skip the
            // `style()` extract + pack round-trip.
            self.set_style(Style::DEFAULT);
            return;
        }
        let mut style = self.style();
        match e {
            SgrEffect::Reset => unreachable!("handled above"),
            SgrEffect::Set(f) => style = style.apply_flags(f, true),
            SgrEffect::Clear(f) => style = style.apply_flags(f, false),
            SgrEffect::Underline(u) => style = style.with_underline_style(u),
            SgrEffect::Fg(spec) => {
                let c = resolve_spec(self.palette_mut(), spec, DEFAULT_FG_ID);
                style = style.with_fg(c);
            }
            SgrEffect::Bg(spec) => {
                let c = resolve_spec(self.palette_mut(), spec, DEFAULT_BG_ID);
                style = style.with_bg(c);
            }
            SgrEffect::UnderlineColor(spec) => {
                let def = style.fg;
                let c = resolve_spec(self.palette_mut(), spec, def);
                style = style.with_underline_color(Some(c));
            }
            SgrEffect::ClearUnderlineColor => {
                style = style.with_underline_color(None);
            }
        }
        self.set_style(style);
    }

    /// Returns the current raw style.
    ///
    /// The cell screen projects its packed [`Style`]. The line screen returns
    /// its flat [`Style`].
    fn style(&self) -> Style;

    /// Replaces the current style.
    ///
    /// The cell screen repacks its pen. The line screen replaces its flat
    /// [`Style`].
    fn set_style(&mut self, style: Style);

    /// Returns mutable access to the screen's palette.
    ///
    /// Used for `SGR` color resolution.
    fn palette_mut(&mut self) -> &mut Palette;

    /// Returns mutable access to the `XTPUSHCOLORS`/`XTPOPCOLORS` color stack.
    fn color_stack_mut(&mut self) -> &mut Vec<(ColorId, ColorId)>;

    /// Pushes the current fg/bg onto the color stack, `CSI #P`.
    fn push_colors(&mut self) {
        let style = self.style();
        self.color_stack_mut().push((style.fg, style.bg));
    }

    /// Pops fg/bg off the color stack for `XTPOPCOLORS`, `CSI #Q`, if any.
    fn pop_colors(&mut self) {
        let Some((fg, bg)) = self.color_stack_mut().pop() else {
            return;
        };
        let style = self.style().with_fg(fg).with_bg(bg);
        self.set_style(style);
    }
}
