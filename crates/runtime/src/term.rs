// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Generic term shell.
//!
//! A PTY, a parser, and the screen's extension slot.

use std::os::fd::{AsFd as _, OwnedFd};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use compact_str::CompactString;
use glam::{U16Vec2, UVec2, Vec2};
use jetfish_geometry::cells_to_px;
use jetfish_protocol::{Result, select_press_encoding};
use jetfish_shell::TermInput;
use vtty::{
    Key, KeyEncoding, KeyEventKind, KeyModes, KittyFlags, Modifiers, MouseButton, Parser,
    encode_key,
};

use crate::{WakeSlot, write_fd_all};

/// The engine extension slot.
///
/// Screen-specific per-engine state the generic [`Term`] shell carries
/// without knowing its shape.
pub trait TermExt {}

/// The default engine extension, no per-screen state.
impl TermExt for () {}

/// The layout debounce, whether a layout is pending and how quickly it
/// settles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cadence {
    /// No pending layout.
    Idle,
    /// Interactive input, key echo/repeat, prompt, paste.
    ///
    /// Repaint on the next frame, ~16ms.
    Interactive,
    /// Continuous bulk output, `cat` or `scp`, coalesced to ~150ms.
    Streaming,
}

impl Cadence {
    /// Returns `true` if a layout is pending.
    #[must_use]
    #[inline]
    pub const fn is_pending(&self) -> bool {
        !matches!(self, Self::Idle)
    }
}

/// A terminal engine.
///
/// One PTY, parser, and input path, plus the extension `E`.
pub struct Term<SCREEN: TermInput, E: TermExt = ()> {
    /// The unique engine id, for log correlation across surfaces/windows.
    pub id: u64,
    /// The screen this engine drives, `Screen<CellState, CellExtend>`.
    pub state: SCREEN,
    /// The VT parser, SIMD fast paths.
    pub parser: Parser,
    /// Raw PTY output bytes from termio to the engine.
    pub pty_rx: Receiver<Vec<u8>>,
    /// The PTY master fd.
    pub pty: OwnedFd,
    /// The PTY child pid.
    ///
    /// Signals SIGHUP on drop and finishes reaping off-thread.
    pub child: u32,
    /// The layout debounce, idle / interactive / streaming.
    pub debounce: Cadence,
    /// The last time PTY data arrived, persists across idle/pending.
    pub last_data: Instant,
    /// The wake callback for the event loop, PTY reader invokes it.
    pub wake: WakeSlot,
    /// The exited flag, set when the PTY reader sees EOF, the shell exited.
    pub exited: Arc<AtomicBool>,
    /// The screen-specific engine state.
    pub ext: E,
}

impl<SCREEN: TermInput, E: TermExt> core::fmt::Debug for Term<SCREEN, E> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Term")
            .field("id", &self.id)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl<SCREEN: TermInput, E: TermExt> Term<SCREEN, E> {
    /// Spawns a shell PTY + reader and assembles the engine shell around
    /// the given screen and extension.
    ///
    /// # Errors
    ///
    /// Returns an error if the pseudo-terminal cannot be opened or its reader
    /// cannot be registered.
    pub fn spawn(config: &crate::pty::PtyConfig<'_>, state: SCREEN, ext: E) -> Result<Self> {
        let (pty, child) = crate::pty::spawn_shell(config)?;
        let wake: WakeSlot = Arc::new(Mutex::new(None));
        let id = crate::utils::next_engine_id();
        let (rx, exited) = crate::register(&pty, wake.clone(), Some(id))?;
        Ok(Self {
            id,
            state,
            parser: Parser::new(),
            pty_rx: rx,
            pty,
            child,
            debounce: Cadence::Idle,
            last_data: Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(Instant::now),
            wake,
            exited,
            ext,
        })
    }

    /// Encodes a key press with the active protocol, kitty, else legacy/`DECCKM`.
    #[must_use]
    pub fn encode_input_key(&self, key: &Key, mods: Modifiers) -> Option<CompactString> {
        let encoding =
            select_press_encoding(self.state.keyboard_flags(), self.state.application_cursor());
        encode_key(key, mods, encoding, KeyEventKind::Press, self.key_modes(), None)
    }

    /// Writes the encoded key bytes to the PTY, with the `pty.in` log line.
    pub fn write_key(&self, key: &Key, mods: Modifiers, b: &[u8]) {
        // No dedup: vim's `gg` repeats arrive under 5 ms apart and must not be
        // swallowed; winit's `is_synthetic` covers platform duplication.
        log::info!(target:
            "pty.in",
            "eng={} key={:?} mods={:?} bytes: {}",
            self.id,
            key,
            mods,
            jetfish_log::escape_bytes(b)
        );
        self.write_pty(b);
    }

    /// Writes raw bytes to the PTY.
    pub fn write_pty(&self, bytes: &[u8]) {
        write_fd_all(self.pty.as_fd(), bytes);
    }

    /// Encodes a press-only key and writes it to the PTY, with the `pty.in` log
    /// line.
    pub fn write_encoded_key(&self, key: &Key, mods: Modifiers) {
        let Some(b) = self.encode_input_key(key, mods) else {
            return;
        };
        self.write_key(key, mods, b.as_bytes());
    }

    /// Returns the grid size in cells, read from the screen.
    ///
    /// `.x` = cols, `.y` = rows.
    #[must_use]
    #[inline]
    pub fn grid(&self) -> U16Vec2 {
        self.state.grid().as_u16vec2()
    }

    /// Returns the grid cell size in whole pixels, read from the screen.
    #[must_use]
    #[inline]
    pub fn cell_size(&self) -> Vec2 {
        self.state.cell_px().as_vec2()
    }

    /// Returns the exact window size for the current grid, rounded to the
    /// nearest pixel, so the grid fills the viewport edge-to-edge.
    #[must_use]
    #[inline]
    pub fn preferred_size(&self) -> UVec2 {
        cells_to_px(self.grid().as_uvec2(), self.cell_size()).round().as_uvec2()
    }

    /// Encodes a full key event, kitty `report_events`/`report_text` when
    /// set, else the press-only legacy path.
    #[must_use]
    pub fn encode_input_key_event(
        &self,
        key: &Key,
        mods: Modifiers,
        kind: KeyEventKind,
        text: Option<&str>,
    ) -> Option<CompactString> {
        let flags = self.state.keyboard_flags();
        let encoding = if flags == 0 {
            if kind != KeyEventKind::Press {
                return None;
            }
            select_press_encoding(flags, self.state.application_cursor())
        } else {
            KeyEncoding::Kitty(flags)
        };
        encode_key(key, mods, encoding, kind, self.key_modes(), text)
    }

    /// Returns the keypad, numlock, and backarrow modes for the encoder.
    fn key_modes(&self) -> KeyModes {
        KeyModes {
            application_keypad: self.state.application_keypad(),
            numlock_ignored: self.state.numlock_ignored(),
            backarrow: self.state.backarrow(),
        }
    }

    /// Returns `true` if kitty `report_all_keys`, flag `8`, is enabled.
    #[must_use]
    #[inline]
    pub fn kitty_report_all_keys(&self) -> bool {
        self.state.keyboard_flags() & KittyFlags::REPORT_ALL_KEYS.bits() != 0
    }

    /// Encodes a mouse report, `SGR`/X10, from 0-based cell coordinates for
    /// the active modes. `DEC 1016` converts them to the whole-pixel size.
    #[must_use]
    pub fn encode_input_mouse(
        &self,
        button: MouseButton,
        x: u16,
        y: u16,
        pressed: bool,
    ) -> Option<Vec<u8>> {
        jetfish_protocol::encode_mouse_report(
            button,
            self.state.mouse_tracking(),
            self.state.cell_px(),
            x,
            y,
            pressed,
        )
    }
}

impl<SCREEN: TermInput, E: TermExt> Drop for Term<SCREEN, E> {
    fn drop(&mut self) {
        terminate_shell(&self.pty, self.child);
    }
}

/// Sends SIGHUP to the shell's foreground and session process groups, then
/// reaps without blocking the render loop.
pub(crate) fn terminate_shell(pty: &OwnedFd, child: u32) {
    use rustix::process::{
        Pid, Signal, WaitOptions, getpgid, kill_process, kill_process_group, waitpid,
    };

    let Some(shell) = i32::try_from(child).ok().and_then(Pid::from_raw) else {
        return;
    };

    let fg_pgid = foreground_pgrp(pty);
    hup_pgid(fg_pgid);
    if let Ok(pgid) = getpgid(Some(shell)) {
        let _ = kill_process_group(pgid, Signal::HUP);
    }

    // Fast path: the shell already exited, e.g. after `exit` or Ctrl-D.
    match waitpid(Some(shell), WaitOptions::NOHANG) {
        Ok(Some(_)) | Err(_) => return,
        Ok(None) => {}
    }

    // Slow path: shell caught or delayed SIGHUP; finish reaping off-thread so
    // closing multiple tabs never stalls the UI/render loop.
    let _ = std::thread::Builder::new().name("reaper".into()).spawn(move || {
        let deadline = Instant::now() + Duration::from_millis(100);
        loop {
            std::thread::sleep(Duration::from_millis(10));
            match waitpid(Some(shell), WaitOptions::NOHANG) {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) if Instant::now() >= deadline => {
                    // Escalate to SIGKILL: the shell ignored SIGHUP, and the
                    // blocking wait below must not hang.
                    if let Ok(pgid) = getpgid(Some(shell)) {
                        let _ = kill_process_group(pgid, Signal::KILL);
                    }
                    let _ = kill_process(shell, Signal::KILL);
                    let _ = waitpid(Some(shell), WaitOptions::empty());
                    break;
                }
                Ok(None) => {
                    if let Ok(pgid) = getpgid(Some(shell)) {
                        let _ = kill_process_group(pgid, Signal::HUP);
                    }
                }
            }
        }
    });
}

/// Signals process group `pgid` with SIGHUP, ignoring non-positive groups.
fn hup_pgid(pgid: i32) {
    use rustix::process::{Pid, Signal, kill_process_group};

    if pgid <= 0 {
        return;
    }
    if let Some(pgid) = Pid::from_raw(pgid) {
        let _ = kill_process_group(pgid, Signal::HUP);
    }
}

/// Returns the PTY slave's foreground process group via `TIOCGPGRP`, `0` on
/// failure.
///
/// `rustix`'s `tcgetpgrp` errors on a `0` pgrp, hence the raw `ioctl`.
pub(crate) fn foreground_pgrp(fd: &OwnedFd) -> i32 {
    use rustix::fd::AsFd;
    use rustix::ioctl::{Getter, Opcode, ioctl, opcode};

    // Linux uses the legacy fixed `0x540F` number; the BSDs and macOS
    // compute it as `_IOR('t', 119, int)`.
    const TIOCGPGRP: Opcode = cfg_select! {
        target_os = "linux" => 0x540F,
        _ => opcode::read::<i32>(b't', 119),
    };

    // SAFETY: `fd` is a valid open PTY master, and `TIOCGPGRP` fills a single
    // `c_int`, matching the `Getter`'s `i32` buffer.
    let getter = unsafe { Getter::<TIOCGPGRP, i32>::new() };
    unsafe { ioctl(fd.as_fd(), getter) }.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use crate::utils::paste_bytes;

    #[test]
    fn bracketed_paste_wraps_multiline_text() {
        // The core fix: multi-line pastes stay inside the `ESC[200~...201~`
        // frame, so the child keeps them in its input buffer.
        assert_eq!(paste_bytes("line1\nline2", true), b"\x1b[200~line1\nline2\x1b[201~");
    }

    #[test]
    fn bracketed_paste_empty() {
        assert_eq!(paste_bytes("", true), b"\x1b[200~\x1b[201~");
    }

    #[test]
    fn unbracketed_paste_keeps_text() {
        assert_eq!(paste_bytes("hello", false), b"hello");
    }

    #[test]
    fn unbracketed_paste_converts_newline_to_cr() {
        // Without 2004, each newline submits.
        assert_eq!(paste_bytes("a\nb", false), b"a\rb");
        // A CRLF collapses to one submit, not two.
        assert_eq!(paste_bytes("a\r\nb", false), b"a\rb");
    }

    #[test]
    fn paste_strips_unsafe_control_bytes() {
        // esc and other control bytes become spaces.
        assert_eq!(paste_bytes("a\x1bb", true), b"\x1b[200~a b\x1b[201~");
        assert_eq!(paste_bytes("a\x00b\x7fc", false), b"a b c");
        assert_eq!(paste_bytes("a\x03b", false), b"a b");
    }
}
