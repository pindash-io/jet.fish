// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Lifecycle impl, poll cadence, settle gaps and scrollback trimming.

use super::*;

impl Lifecycle for CellTerm {
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn poll(&mut self) -> Result<bool, jetfish_protocol::Error> {
        let _frame = TraceFrame::new("cell_poll");
        let mut drained = 0_usize;
        // Flush a debounced resize winsize once the drag has been quiet.
        self.flush_pending_winsize();
        // Snapshot the sync flag before the drain so `CSI ?2026 l` in this
        // chunk is the frame-complete signal.
        let was_sync = self.0.state.synchronized_output_active();
        let pre_lines = self.0.state.line_count();
        // Keep only `IMPLICIT_FRAME`; `SAW_SYNC` starts set while sync is
        // active.
        let mut signals = self.0.ext.resize.signals & PollSignals::IMPLICIT_FRAME;
        if self.0.last_data.elapsed() >= SYNC_QUIET_GAP {
            signals |= PollSignals::QUIET_BEFORE;
        }
        if was_sync {
            signals |= PollSignals::WAS_SYNC | PollSignals::SAW_SYNC;
        }
        // Snapshot cells, cursor, and alt so a metadata-only chunk, `OSC 0/2`,
        // can be dropped.
        let pre_gen = self.0.state.content_gen();
        let pre_cursor = (self.0.state.cursor_col(), self.0.state.cursor_row());
        let pre_alt = self.0.state.is_alt();
        // Trim incrementally once the ring doubles the scrollback limit.
        let burst_trim_threshold =
            self.0.ext.scrollback.limit.saturating_mul(2).max(SCROLLBACK_BURST_TRIM_MIN);
        while let Ok(data) = self.0.pty_rx.try_recv() {
            drained += data.len();
            // `?1000l` inside the final self-contained sync is the TUI exit.
            signals |= PollSignals::HAD_DATA;
            let mut rest = data.as_slice();
            while !rest.is_empty() {
                // Scan for the sync and TUI-exit sequences.
                let i = self.0.parser.scanner.first_non_printable_ascii(rest);
                if i >= rest.len() {
                    break;
                }
                if rest[i] == b'\x1b' {
                    match rest.get(i + 1..i + 7) {
                        Some(b"[?2026") => signals |= PollSignals::SAW_SYNC,
                        Some(b"[?1000") if matches!(rest.get(i + 7), Some(b'l')) => {
                            signals |= PollSignals::SAW_TUI_EXIT;
                        }
                        _ => {}
                    }
                }
                rest = &rest[i + 1..];
            }
            self.0.parser.advance(&mut self.0.state, &data);
            if self.0.state.lines.len() > burst_trim_threshold {
                self.trim_and_archive(false);
            }
        }
        // Re-arm the reader after backpressure.
        self.0.pty_resume.resume();
        // Flush query replies, `DECRQSS`/`XTGETTCAP`/`…` to the PTY.
        if let Some(reply) = self.0.state.take_pending_reply() {
            self.0.write_pty(&reply);
        }
        if signals.had_data()
            && self.0.state.content_gen() == pre_gen
            && (self.0.state.cursor_col(), self.0.state.cursor_row()) == pre_cursor
            && self.0.state.is_alt() == pre_alt
        {
            // Title/clipboard/notification only: do not arm the debounce.
            signals.remove(PollSignals::HAD_DATA);
        }
        self.0.ext.resize.signals = signals;
        if signals.had_data() {
            log::info!(target: "poll",
                "eng={} (cell) data arrived: lines={} cursor=({},{})",
                self.0.id,
                self.0.state.line_count(),
                self.0.state.cursor_col(),
                self.0.state.cursor_row(),
            );
            self.trim_and_archive(true);
            // The alt screen never trims; reclaim the arena's dead bytes.
            if self.0.state.is_alt() {
                self.0.state.compact_text_arena();
            }
            let text_cap = self.0.state.text.capacity();
            let styles = self.0.state.styles.len();
            if text_cap > 32 * 1024 * 1024 || styles > 4096 {
                log::info!(target: "mem",
                    "eng={} text_cap={} styles={} lines={} alt={}",
                    self.0.id,
                    text_cap,
                    styles,
                    self.0.state.line_count(),
                    self.0.state.is_alt(),
                );
            }
            // Advance the cadence and persist the sync detector.
            self.advance_cadence(drained);
        }
        let (mut settle, throttle) = self.relayout_windows();
        // The implicit alt frame closes on a quiet gap, short for a sync-less
        // TUI, long for `?2026`.
        if signals.implicit_frame() {
            settle = if self.0.ext.resize.saw_sync {
                RESIZE_FRAME_SETTLE
            } else {
                IMPLICIT_FRAME_SETTLE
            };
        }
        let sync = self.sync_frame();
        // Hold the overflow count across the TUI exit so the anchor doesn't
        // flip.
        if sync.contains(SyncFrame::EXIT) {
            self.0.ext.resize.post_tui = true;
        }
        if self.0.ext.resize.post_tui && self.0.state.line_count() > pre_lines {
            self.0.ext.resize.post_tui = false;
        }
        let bump = self.should_bump(sync, settle, throttle);
        if bump {
            self.0.ext.shaping.layout_gen = self.0.ext.shaping.layout_gen.wrapping_add(1);
            self.0.debounce = jetfish_runtime::Cadence::Idle;
            self.0.ext.shaping.last_relayout = std::time::Instant::now();
            // Close the implicit alt-screen frame so the layout stops being
            // deferred.
            self.0.ext.resize.signals.remove(PollSignals::IMPLICIT_FRAME);
            self.0.ext.resize.frame_armed_at = None;
        }
        Ok(signals.had_data() || self.0.debounce.is_pending())
    }

    fn layout_generation(&self) -> u64 {
        self.0.ext.shaping.layout_gen
    }

    fn exited(&self) -> bool {
        self.0.exited.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn set_wake(&mut self, wake: Option<jetfish_protocol::WakeCallback>) {
        *jetfish_globals::lock(&self.0.wake) = wake;
    }

    fn activity(&self) -> Activity {
        self.0.state.activity()
    }

    fn shell_exit_code(&self) -> Option<i32> {
        self.0.state.shell_exit_code()
    }

    fn shell_cmdline(&self) -> Option<&str> {
        self.0.state.shell_cmdline()
    }

    fn take_requested_resize(&mut self) -> Option<USizeVec2> {
        self.0.state.take_requested_resize()
    }
}
