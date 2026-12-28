// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Deferred command queue.
//!
//! [`Commands`] buffers [`Command`]s and flushes them via
//! [`Commands::apply_to`]. It also implements [`Perform`].

use alloc::vec::Vec;

use jetfish_geometry::{CursorPos, Grid, Margins, ScrollRegion};
use vtty::Perform;

use crate::command::{Command, Csi, CsiCtx, Esc, Move, Osc, Osc52};

mod apply;

pub use apply::Apply;

/// A buffer of [`Command`]s plus the decode context. Push commands, then apply
/// the batch via [`Self::apply_to`].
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
            // A conventional `80x24` grid for screen-less decode.
            ctx: CsiCtx {
                size: Grid::new(80, 24),
                scroll: ScrollRegion::new(0, 23),
                margin: Margins::new(0, 79),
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

    /// Buffers a command, chainable.
    pub fn push(&mut self, cmd: Command) -> &mut Self {
        self.queue.push(cmd);
        self
    }

    /// Buffers several commands, chainable.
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

    /// Iterates the buffered commands, in push order.
    pub fn iter(&self) -> core::slice::Iter<'_, Command> {
        self.queue.iter()
    }

    /// Drains the buffered commands, in push order, leaving the queue empty.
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
    /// Moves the cursor to `row`,`col`, 0-based.
    pub fn move_to(&mut self, row: usize, col: usize) -> &mut Self {
        self.push(Command::Move(Move::To(CursorPos::new(col, row))))
    }

    /// Erases the display, `ED`.
    ///
    /// `0` below, `1` above, `2` all, `3` scrollback.
    pub fn erase_display(&mut self, mode: u8) -> &mut Self {
        self.push(Command::EraseDisplay(mode))
    }

    /// Scrolls the region up `n` lines, `SU`.
    pub fn scroll_up(&mut self, n: usize) -> &mut Self {
        self.push(Command::ScrollUp(n))
    }

    /// Scrolls the region down `n` lines, `SD`.
    pub fn scroll_down(&mut self, n: usize) -> &mut Self {
        self.push(Command::ScrollDown(n))
    }

    /// Sets the scroll region, 0-based, inclusive, `DECSTBM`.
    pub fn set_scroll_region(&mut self, top: usize, bottom: usize) -> &mut Self {
        self.push(Command::SetScrollRegion { top, bottom })
    }

    /// Saves the cursor, `DECSC`.
    pub fn save_cursor(&mut self) -> &mut Self {
        self.push(Command::SaveCursor)
    }

    /// Restores the cursor, `DECRC`.
    pub fn restore_cursor(&mut self) -> &mut Self {
        self.push(Command::RestoreCursor)
    }

    /// Performs a full reset, `RIS`.
    pub fn reset(&mut self) -> &mut Self {
        self.push(Command::Reset)
    }

    /// Performs a soft reset, `DECSTR`.
    pub fn soft_reset(&mut self) -> &mut Self {
        self.push(Command::SoftReset)
    }
}

/// Decodes `CSI` / `ESC` / `OSC` into the buffer.
///
/// Uses the `CsiCtx` and `Osc52`, and drops text and `DCS` passthrough.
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
mod tests;
