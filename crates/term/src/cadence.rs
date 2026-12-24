// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Poll cadence, resize coalescing and sync-frame classification.

use super::*;

impl CellTerm {
    /// Sends the `DEC 2048` in-band resize report.
    pub(crate) fn in_band_resize_report(&mut self, ws: rustix::termios::Winsize) {
        let Some(report) =
            self.0.state.in_band_resize_report(ws.ws_xpixel as u32, ws.ws_ypixel as u32)
        else {
            return;
        };
        self.0.write_pty(report.as_bytes());
    }

    /// Flushes a coalesced MAIN-screen winsize once its one-shot timer
    /// has elapsed.
    pub(crate) fn flush_pending_winsize(&mut self) {
        let Some(ws) = self.0.ext.resize.pending_winsize else {
            return;
        };
        let due = self.0.ext.resize.last_winsize.is_some_and(|t| {
            t.elapsed().as_millis() >= jetfish_engine::tuning::SIGWINCH_COALESCE_MS as u128
        });
        if !due {
            return;
        }
        self.0.ext.resize.pending_winsize = None;
        self.0.ext.resize.last_winsize = None;
        if let Err(e) = rustix::termios::tcsetwinsize(&self.0.pty, ws) {
            log::info!(target: "resize", "eng={} tcsetwinsize failed: {e}", self.0.id);
        }
        self.in_band_resize_report(ws);
    }

    /// Classifies this poll's `DEC 2026` synchronized-output semantics into a
    /// [`SyncFrame`].
    pub(crate) fn sync_frame(&self) -> SyncFrame {
        let signals = self.0.ext.resize.signals;
        let active = self.0.state.synchronized_output_active();
        let alt = self.0.state.is_alt();
        let streaming = self.0.debounce == jetfish_runtime::Cadence::Streaming;
        let framed =
            signals.saw_sync() || self.0.ext.resize.saw_sync || active || signals.implicit_frame();
        let mut sync = SyncFrame::empty();
        // `?2026l` closes the frame; an ALT-screen `?2026h…?2026l` closes too,
        // except the first frame after a quiet gap, which settles.
        sync.set(
            SyncFrame::ENDED,
            (signals.was_sync() || (alt && signals.saw_sync() && !signals.quiet_before()))
                && !active,
        );
        sync.set(SyncFrame::FRAMED, framed);
        sync.set(SyncFrame::DRAW, signals.had_data() && framed && !alt && streaming);
        sync.set(
            SyncFrame::EXIT,
            signals.had_data() && !alt && signals.saw_sync() && !active && signals.saw_tui_exit(),
        );
        sync
    }

    /// Returns `true` if this poll advances the layout generation.
    pub(crate) fn should_bump(
        &self,
        sync: SyncFrame,
        settle: std::time::Duration,
        throttle: std::time::Duration,
    ) -> bool {
        // A resize-hold frame closes when the child's data-carrying `?2026l`
        // lands; the armed-time quiet gap is the backstop.
        if self.0.ext.resize.signals.implicit_frame() && self.0.state.is_alt() {
            if sync.contains(SyncFrame::ENDED) && self.0.ext.resize.signals.had_data() {
                return true;
            }
            return self.0.debounce != jetfish_runtime::Cadence::Idle
                && self.0.ext.resize.frame_armed_at.is_some_and(|t| t.elapsed() >= settle);
        }
        match self.0.debounce {
            jetfish_runtime::Cadence::Idle => false,
            // Interactive input coalesces on the quiet gap only; the throttle
            // must not fire while a burst is still settling.
            jetfish_runtime::Cadence::Interactive => {
                sync.contains(SyncFrame::ENDED)
                    || sync.contains(SyncFrame::DRAW)
                    || sync.contains(SyncFrame::EXIT)
                    || ((!sync.contains(SyncFrame::FRAMED) || self.0.state.is_alt())
                        && self.0.last_data.elapsed() >= settle)
            }
            jetfish_runtime::Cadence::Streaming => {
                sync.contains(SyncFrame::ENDED)
                    || sync.contains(SyncFrame::DRAW)
                    || sync.contains(SyncFrame::EXIT)
                    || ((!sync.contains(SyncFrame::FRAMED) || self.0.state.is_alt())
                        && self.0.last_data.elapsed() >= settle)
                    || (!sync.contains(SyncFrame::FRAMED)
                        && self.0.ext.shaping.last_relayout.elapsed() >= throttle)
            }
        }
    }

    /// Returns the relayout windows for the current cadence, `(settle, throttle)`.
    pub(crate) fn relayout_windows(&self) -> (std::time::Duration, std::time::Duration) {
        let tuning = jetfish_globals::debounce();
        let streaming = if self.0.state.is_alt() {
            std::time::Duration::from_millis(tuning.alt_relayout_ms)
        } else {
            std::time::Duration::from_millis(tuning.stream_relayout_ms)
        };
        match self.0.debounce {
            jetfish_runtime::Cadence::Idle => {
                (std::time::Duration::ZERO, std::time::Duration::ZERO)
            }
            jetfish_runtime::Cadence::Interactive => (
                std::time::Duration::from_millis(jetfish_engine::tuning::INTERACTIVE_SETTLE_MS),
                std::time::Duration::from_millis(tuning.alt_relayout_ms),
            ),
            jetfish_runtime::Cadence::Streaming => (streaming, streaming),
        }
    }

    /// Advances the cadence from this burst and persists the sync detector.
    pub(crate) fn advance_cadence(&mut self, drained: usize) {
        let signals = self.0.ext.resize.signals;
        let was_sync = signals.was_sync();
        let saw_sync = signals.saw_sync();
        let debounce = jetfish_globals::debounce();
        let interactive = debounce.is_interactive(self.0.last_data.elapsed(), drained)
            || was_sync
            || self.0.state.synchronized_output_active()
            || (self.0.state.is_alt() && saw_sync);
        self.0.last_data = std::time::Instant::now();
        self.0.debounce = if interactive {
            jetfish_runtime::Cadence::Interactive
        } else {
            jetfish_runtime::Cadence::Streaming
        };
        // An ALT-screen TUI keeps its sync status until it exits; a MAIN-screen
        // TUI's next non-sync chunk clears it.
        self.0.ext.resize.saw_sync =
            saw_sync || (self.0.state.is_alt() && self.0.ext.resize.saw_sync);
    }
}
