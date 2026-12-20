// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Deferred command queue.
//!
//! [`Commands`] buffers [`Command`]s and flushes them via
//! [`Commands::apply_to`]; it also implements [`Perform`], so a parser can
//! decode a stream into a list without a live screen.

use alloc::vec::Vec;

use glam::USizeVec2;
use jetfish_color::Palette;
use jetfish_geometry::{CursorPos, Grid};
use jetfish_style::Style;
use smallvec::SmallVec;
use vtty::{ColorId, DEFAULT_BG_ID, DEFAULT_FG_ID, Perform, SgrEffect, TermFlags};

use crate::command::{Command, Csi, CsiCtx, Esc, Move, Osc, Osc52, Sgr, resolve_spec};

/// The target that executes a semantic command.
///
/// `CellScreen` implements this; the trait exists so [`Commands`] can apply
/// to a grid model.
pub trait Apply {
    /// Applies one decoded command.
    fn apply(&mut self, cmd: Command);

    /// Flushes any buffered printable run.
    ///
    /// Called before a control sequence is decoded; the cell screen batches
    /// text, so the default is a no-op.
    fn flush(&mut self) {}

    /// Returns the `CSI` decode context.
    ///
    /// Grid / scroll region / origin mode, used to normalize coordinates while
    /// parsing `CSI`.
    fn decode_ctx(&self) -> CsiCtx;

    /// Returns the `OSC` 52 clipboard access policy used when decoding `OSC 52`.
    fn osc_policy(&self) -> Osc52;

    /// Dispatches `SGR` directly for the `CSI ... m` hot path.
    ///
    /// The default builds the owned [`Sgr`]; screens that decode `SGR` in place
    /// override this to skip the `Command`/`SmallVec` copy.
    fn apply_sgr(&mut self, params: &[i32], sep: u16) {
        self.apply(Command::Sgr(Sgr::new(SmallVec::from(params), sep)));
    }

    /// Takes the 24-byte [`Move`] instead of the whole [`Command`].
    ///
    /// The cursor-motion family skips the owned command; the default wraps it
    /// back into `Command`.
    fn dispatch_move(&mut self, m: Move) {
        self.apply(Command::Move(m));
    }

    /// Takes the mode byte and line/display flag instead of the [`Command`].
    ///
    /// Direct erase dispatch for `CSI Ps J` / `CSI Ps K`, both forms.
    fn dispatch_erase(&mut self, mode: u8, line: bool, selective: bool) {
        self.apply(match (line, selective) {
            (false, false) => Command::EraseDisplay(mode),
            (true, false) => Command::EraseLine(mode),
            (false, true) => Command::SelectiveEraseDisplay(mode),
            (true, true) => Command::SelectiveEraseLine(mode),
        });
    }

    /// Dispatches a mode directly for the single-mode form.
    ///
    /// `CSI Ps h` / `CSI Ps l` (`?2026h`, `?25l`), including the `?` spelling.
    fn dispatch_mode(&mut self, code: i32, private: bool, on: bool) {
        let mode = TermFlags::from_mode_code(code, private);
        if mode.is_empty() {
            return;
        }
        self.apply(Command::SetMode { mode, on });
    }

    /// Dispatches `CUP` directly for the `CSI r ; c H` hot path.
    ///
    /// `pos` is the 0-based `(col, row)`, `DECOM` already applied; the default
    /// falls back to [`Apply::apply`].
    fn move_to(&mut self, pos: CursorPos) {
        self.apply(Command::Move(Move::To(pos)));
    }

    /// Applies one parsed `SGR` effect to the screen's style state.
    ///
    /// Via a [`Style`] round-trip instead of re-encoding a `Command` default
    /// per sequence.
    fn apply_effect(&mut self, e: SgrEffect) {
        if matches!(e, SgrEffect::Reset) {
            // Reset discards the current style entirely: skip the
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
    /// The cell screen projects its packed [`Style`]; the line screen returns
    /// its flat [`Style`].
    fn style(&self) -> Style;

    /// Replaces the current style.
    ///
    /// The cell screen repacks its pen; the line screen replaces its flat
    /// [`Style`].
    fn set_style(&mut self, style: Style);

    /// Returns mutable access to the screen's palette.
    ///
    /// Used for `SGR` color resolution.
    fn palette_mut(&mut self) -> &mut Palette;

    /// Returns mutable access to the XTPUSHCOLORS/XTPOPCOLORS color stack.
    fn color_stack_mut(&mut self) -> &mut Vec<(ColorId, ColorId)>;

    /// Pushes the current fg/bg onto the color stack (`CSI #P`).
    fn push_colors(&mut self) {
        let style = self.style();
        self.color_stack_mut().push((style.fg, style.bg));
    }

    /// Pops fg/bg off the color stack for XTPOPCOLORS (`CSI #Q`), if any.
    fn pop_colors(&mut self) {
        let Some((fg, bg)) = self.color_stack_mut().pop() else {
            return;
        };
        let style = self.style().with_fg(fg).with_bg(bg);
        self.set_style(style);
    }
}

/// A buffer of [`Command`]s plus the decode context (`CsiCtx` / `Osc52`)
/// used when acting as a [`Perform`] sink. Push commands (or chain the fluent
/// helpers), then apply the batch via [`Self::apply_to`].
///
/// # Examples
///
/// ```
/// use jetfish_command::{Command, Commands};
///
/// let mut commands = Commands::new();
/// commands.push(Command::Reset);
/// assert_eq!(commands.len(), 1);
/// ```
#[derive(Debug)]
pub struct Commands {
    queue: Vec<Command>,
    ctx: CsiCtx,
    osc52: Osc52,
}

impl Default for Commands {
    #[inline]
    fn default() -> Self {
        Self {
            queue: Vec::new(),
            // A conventional 80x24 grid for screen-less decode.
            ctx: CsiCtx {
                size: Grid::new(80, 24),
                scroll: USizeVec2::new(0, 23),
                margin: USizeVec2::new(0, 79),
                decom: false,
            },
            osc52: Osc52::default(),
        }
    }
}

impl Commands {
    /// Creates an empty command queue with the default decode context.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Buffers a command (chainable).
    pub fn push(&mut self, cmd: Command) -> &mut Self {
        self.queue.push(cmd);
        self
    }

    /// Buffers several commands (chainable).
    pub fn extend(&mut self, cmds: impl IntoIterator<Item = Command>) -> &mut Self {
        self.queue.extend(cmds);
        self
    }

    /// Returns `true` if no commands are buffered.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Returns the number of buffered commands.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.queue.len()
    }

    /// Drops all buffered commands.
    pub fn clear(&mut self) {
        self.queue.clear();
    }

    /// Iterates the buffered commands (in push order).
    pub fn iter(&self) -> core::slice::Iter<'_, Command> {
        self.queue.iter()
    }

    /// Drains the buffered commands (in push order), leaving the queue empty.
    pub fn drain(&mut self) -> alloc::vec::Drain<'_, Command> {
        self.queue.drain(..)
    }

    /// Applies every buffered command to `target`, draining the queue.
    pub fn apply_to<T: Apply + ?Sized>(&mut self, target: &mut T) {
        for cmd in self.drain() {
            target.apply(cmd);
        }
    }

    /// `CUP` / `HVP`.
    ///
    /// Moves the cursor to `row`,`col` (0-based).
    pub fn move_to(&mut self, row: usize, col: usize) -> &mut Self {
        self.push(Command::Move(Move::To(CursorPos::new(col, row))))
    }

    /// Erases the display (`ED`).
    ///
    /// `0` below, `1` above, `2` all, `3` scrollback.
    pub fn erase_display(&mut self, mode: u8) -> &mut Self {
        self.push(Command::EraseDisplay(mode))
    }

    /// Scrolls the region up `n` lines (`SU`).
    pub fn scroll_up(&mut self, n: usize) -> &mut Self {
        self.push(Command::ScrollUp(n))
    }

    /// Scrolls the region down `n` lines (`SD`).
    pub fn scroll_down(&mut self, n: usize) -> &mut Self {
        self.push(Command::ScrollDown(n))
    }

    /// Sets the scroll region (0-based, inclusive) (`DECSTBM`).
    pub fn set_scroll_region(&mut self, top: usize, bottom: usize) -> &mut Self {
        self.push(Command::SetScrollRegion { top, bottom })
    }

    /// Saves the cursor (`DECSC`).
    pub fn save_cursor(&mut self) -> &mut Self {
        self.push(Command::SaveCursor)
    }

    /// Restores the cursor (`DECRC`).
    pub fn restore_cursor(&mut self) -> &mut Self {
        self.push(Command::RestoreCursor)
    }

    /// Performs a full reset (`RIS`).
    pub fn reset(&mut self) -> &mut Self {
        self.push(Command::Reset)
    }

    /// Performs a soft reset (`DECSTR`).
    pub fn soft_reset(&mut self) -> &mut Self {
        self.push(Command::SoftReset)
    }
}

/// Decodes `CSI` / `ESC` / `OSC` into the buffer.
///
/// Uses the `CsiCtx` and `Osc52`, and drops text and DCS passthrough.
impl Perform for Commands {
    fn csi_dispatch(&mut self, params: &[i32], sep: u16, inters: &[u8], action: u8) {
        let Some(cmd) = Csi::parse(params, sep, inters, action, self.ctx) else {
            return;
        };
        self.queue.push(cmd);
    }

    fn esc_dispatch(&mut self, inters: &[u8], byte: u8) {
        let Some(cmd) = Esc::parse(inters, byte) else {
            return;
        };
        self.queue.push(cmd);
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell: bool) {
        let Some(cmd) = Osc::parse(params, self.osc52) else {
            return;
        };
        self.queue.push(cmd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OscCommand;

    /// Fluent helpers must buffer commands in push order.
    ///
    /// `apply_to` must drain the queue into the target in that order.
    #[test]
    fn fluent_helpers_buffer_and_apply_in_order() {
        struct Recorder(Vec<Command>);
        impl Apply for Recorder {
            fn apply(&mut self, cmd: Command) {
                self.0.push(cmd);
            }

            fn decode_ctx(&self) -> CsiCtx {
                CsiCtx::default()
            }

            fn osc_policy(&self) -> Osc52 {
                Osc52::default()
            }

            fn style(&self) -> Style {
                Style::DEFAULT
            }

            fn set_style(&mut self, _style: Style) {}

            fn palette_mut(&mut self) -> &mut Palette {
                unreachable!("Recorder never applies SGR effects")
            }

            fn color_stack_mut(&mut self) -> &mut Vec<(ColorId, ColorId)> {
                unreachable!("Recorder never applies color-stack commands")
            }
        }

        let mut commands = Commands::new();
        commands.move_to(1, 2).erase_display(2).scroll_up(3).save_cursor();
        assert_eq!(commands.len(), 4);

        let mut target = Recorder(Vec::new());
        commands.apply_to(&mut target);
        assert!(commands.is_empty());
        assert_eq!(target.0.len(), 4);
        core::assert_matches!(
            target.0[0],
            Command::Move(Move::To(pos)) if pos.x == 2 && pos.y == 1
        );
        core::assert_matches!(target.0[1], Command::EraseDisplay(2));
        core::assert_matches!(target.0[2], Command::ScrollUp(3));
        core::assert_matches!(target.0[3], Command::SaveCursor);
    }

    /// As a `Perform` sink, the parser decodes a byte stream without a screen.
    ///
    /// Text is dropped and `CSI`/`ESC`/`OSC` are captured.
    #[test]
    fn parses_bytes_into_commands_without_a_screen() {
        let mut commands = Commands::new();
        let mut parser = vtty::Parser::new();
        parser.advance(&mut commands, b"\x1b[2J\x1b[3;5H\x1b[K hello \x1b[m");
        assert_eq!(commands.len(), 4);
        core::assert_matches!(commands.iter().next(), Some(Command::EraseDisplay(2)));
        core::assert_matches!(
            commands.iter().nth(1),
            Some(Command::Move(Move::To(pos))) if pos.x == 4 && pos.y == 2
        );
        core::assert_matches!(commands.iter().nth(2), Some(Command::EraseLine(0)));
        core::assert_matches!(commands.iter().nth(3), Some(Command::Sgr(_)));
    }

    /// The empty `OSC 52` selector copies to the default clipboard.
    ///
    /// Empty means the default `c` clipboard (tmux copies a mouse selection
    /// with `OSC 52 ;; <base64>`).
    #[test]
    fn osc52_empty_selector_copies_to_the_default_clipboard() {
        let mut commands = Commands::new();
        let mut parser = vtty::Parser::new();
        parser.advance(&mut commands, b"\x1b]52;;aGVsbG8=\x1b\\");
        assert_eq!(commands.len(), 1);
        core::assert_matches!(
            commands.iter().next(),
            Some(Command::Osc(OscCommand::SetClipboard(p))) if p == "aGVsbG8="
        );
    }
}
