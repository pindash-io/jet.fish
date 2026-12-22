// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The screen shared-title methods.

use super::*;

impl<S: State, T> Screen<S, T> {
    /// Sets the `XTITLEMODES` encoding mode, `CSI > Ps t`.
    pub const fn set_title_mode(&mut self, mode: u8) {
        self.shared.window_title.mode = mode;
    }

    /// Sets the window/icon title, `OSC 0/1/2`, hex-decoding it under
    /// `XTITLEMODES` mode 0.
    ///
    /// A plain title stores as-is, skipping the decode/re-encode.
    pub fn set_title(&mut self, title: CompactString) {
        let bytes = title.as_bytes();
        self.shared.window_title.title = Some(
            if self.shared.window_title.mode == 0
                && bytes.len().is_multiple_of(2)
                && bytes.iter().all(u8::is_ascii_hexdigit)
            {
                CompactString::from_utf8_lossy(&hex_decode(bytes))
            } else {
                title
            },
        );
    }

    /// Pushes the current title onto the `CSI 22 t` stack.
    pub fn push_title(&mut self) {
        let Some(t) = self.shared.window_title.title.clone() else {
            return;
        };
        self.shared.window_title.stack.push(t);
    }

    /// Pops and restores the title, `CSI 23 t`.
    pub fn pop_title(&mut self) {
        self.shared.window_title.title = self.shared.window_title.stack.pop();
    }

    /// Queues a desktop notification, `OSC 9` / `OSC 777` `notify`.
    pub fn notify(&mut self, message: CompactString) {
        self.shared.notification = Some(message);
    }

    /// Queues a titled desktop notification, `OSC 99`.
    pub fn notify_full(&mut self, title: Option<CompactString>, body: Option<CompactString>) {
        let message = match (title.filter(|s| !s.is_empty()), body.filter(|s| !s.is_empty())) {
            (Some(mut t), Some(b)) => {
                t.push_str(": ");
                t.push_str(&b);
                t
            }
            (Some(t), None) => t,
            (None, Some(b)) => b,
            _ => return,
        };
        self.shared.notification = Some(message);
    }

    /// Stores an `OSC 52` clipboard payload, base64 bytes.
    pub fn set_clipboard(&mut self, payload: &[u8]) {
        self.shared.clipboard.payload = Some(payload.to_vec());
    }

    /// Queues an `OSC 22` mouse-cursor icon name.
    pub fn set_mouse_cursor(&mut self, name: CompactString) {
        self.shared.mouse_cursor = Some(name);
    }

    /// Returns the `OSC 52` clipboard payload, base64 bytes, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_clipboard(&mut self) -> Option<Vec<u8>> {
        self.shared.clipboard.payload.take()
    }

    /// Returns the queued window title, `OSC 0/1/2`, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_title(&mut self) -> Option<CompactString> {
        self.shared.window_title.title.take()
    }

    /// Returns the current window title, `OSC 0/1/2`, without consuming it.
    #[must_use]
    #[inline]
    pub fn title(&self) -> Option<&str> {
        self.shared.window_title.title.as_deref()
    }

    /// Stores an `OSC 7501` program-status report.
    pub fn set_program_status(&mut self, status: ProgramStatus) {
        self.shared.program_status = Some(status);
    }

    /// Returns the queued desktop notification, `OSC 9` / `OSC 777`, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_notification(&mut self) -> Option<CompactString> {
        self.shared.notification.take()
    }

    /// Returns `true` if a `BEL`, `0x07` arrived since the last
    /// consume, and clear it.
    #[must_use]
    #[inline]
    pub fn take_bell(&mut self) -> bool {
        core::mem::take(&mut self.shared.bell_pending)
    }

    /// Returns the queued `OSC 52` read query selector,
    /// `c`/`p`/`s`, consumed once.
    #[must_use]
    #[inline]
    pub const fn take_clipboard_query(&mut self) -> Option<u8> {
        self.shared.clipboard.pending_query.take()
    }

    /// Queues an `OSC 52` read-query selector, `c`/`p`/`s`.
    pub const fn set_clipboard_query(&mut self, selector: u8) {
        self.shared.clipboard.pending_query = Some(selector);
    }

    /// Sets the `OSC 52` access policy.
    pub const fn set_osc52(&mut self, policy: Osc52) {
        self.shared.clipboard.policy = policy;
    }

    /// Returns the queued `OSC 22` mouse cursor icon name, consumed once.
    pub const fn take_mouse_cursor(&mut self) -> Option<CompactString> {
        self.shared.mouse_cursor.take()
    }
}
