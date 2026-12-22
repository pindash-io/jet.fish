// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Main and alternate buffer shell.
//!
//! `Screen<S, T>` holds a main and an alternate buffer and derefs to the
//! active one.

use alloc::sync::Arc;
use alloc::vec::Vec;

use compact_str::CompactString;
use glam::USizeVec2;
use jetfish_color::{Defaults, Palette, color_scheme};
use jetfish_command::{
    ColorCommand, KittyColorOp, Osc52, QueryContext, color_scheme_report, color_stack_report,
    decrqm_status, is_permanently_reset, kitty_color_apply, termcap_reply,
};
use jetfish_geometry::Grid;
use jetfish_protocol::{Activity, Progress, hex_decode};
use vtty::{CursorStyle, ProgramStatus, Scs, TermFlags};

use super::color::{apply_color_shared, materialize_palette};
use super::input::TermInput;
use super::state::State;
use crate::{ScreenShared, TerminalInfo};

/// The main and alternate buffers plus the active flag.
///
/// `Deref` routes field access to the active buffer.
#[derive(Debug)]
pub struct Screen<S: State, T = ()> {
    /// The normal, main buffer.
    pub main: S,
    /// The alternate buffer, `CSI ?47/1047/1049h`.
    pub alt: S,
    /// Returns `true` if the alternate buffer is active.
    pub alt_active: bool,
    /// The shared per-screen state, palette, dimensions, title, clipboard, and
    /// PTY, plus the screen-specific extension `T`.
    pub shared: ScreenShared<T>,
}

impl<S: State, T: Default> Screen<S, T> {
    /// Creates a screen with two fresh buffers and the default identity.
    #[must_use]
    pub fn new(grid: Grid) -> Self {
        Self::with_info(grid, TerminalInfo::default())
    }

    /// Creates a screen with two fresh buffers and the given identity.
    #[must_use]
    pub fn with_info(grid: Grid, info: TerminalInfo) -> Self {
        Self {
            main: S::fresh(grid),
            alt: S::fresh(grid),
            alt_active: false,
            shared: ScreenShared::with_info(grid, info),
        }
    }
}

impl<S: State, T> Screen<S, T> {
    /// Returns the active buffer.
    #[must_use]
    #[inline]
    pub const fn state(&self) -> &S {
        if self.alt_active { &self.alt } else { &self.main }
    }

    /// Returns mutable access to the active buffer.
    #[inline]
    pub const fn state_mut(&mut self) -> &mut S {
        if self.alt_active { &mut self.alt } else { &mut self.main }
    }

    /// Returns `true` if the alternate buffer is active.
    #[must_use]
    #[inline]
    pub const fn is_alt(&self) -> bool {
        self.alt_active
    }

    /// Returns the active buffer's shell activity state, `OSC 133` A/C/D +
    /// `OSC 9;4`.
    #[must_use]
    #[inline]
    pub fn activity(&self) -> Activity {
        self.state().activity()
    }

    /// Returns the active buffer's `OSC 9;4` progress-bar state.
    #[must_use]
    #[inline]
    pub fn progress(&self) -> Progress {
        self.state().progress()
    }

    /// Returns the active buffer's last `OSC 133` exit code, `D;<code>`.
    #[must_use]
    #[inline]
    pub fn shell_exit_code(&self) -> Option<i32> {
        self.state().shell_exit_code()
    }

    /// Returns the active buffer's last `OSC 133` command
    /// line, `C;cmdline_url=...`.
    #[must_use]
    #[inline]
    pub fn shell_cmdline(&self) -> Option<&str> {
        self.state().shell_cmdline()
    }

    /// Queues a host reply in `pending_reply`. The engine flushes it to
    /// the PTY after `advance`, the in-memory harness asserts on it directly.
    pub fn push_reply(&mut self, reply: &[u8]) {
        match &mut self.shared.pending_reply {
            Some(buf) => buf.extend_from_slice(reply),
            None => self.shared.pending_reply = Some(reply.to_vec()),
        }
    }

    /// Takes the queued host reply, if any.
    pub const fn take_pending_reply(&mut self) -> Option<Vec<u8>> {
        self.shared.pending_reply.take()
    }
}

impl<S: State, T> core::ops::Deref for Screen<S, T> {
    type Target = S;

    fn deref(&self) -> &S {
        self.state()
    }
}

impl<S: State, T> core::ops::DerefMut for Screen<S, T> {
    fn deref_mut(&mut self) -> &mut S {
        self.state_mut()
    }
}

impl<S: State, T> TermInput for Screen<S, T> {
    type State = S;

    fn state(&self) -> &S {
        Self::state(self)
    }

    fn grid(&self) -> USizeVec2 {
        self.shared.grid
    }

    fn cell_px(&self) -> USizeVec2 {
        self.shared.cell
    }
}

mod palette;
mod query;
mod reset;
mod title;
