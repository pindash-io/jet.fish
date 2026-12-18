// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The logger installer, the span reporter, the root-span guard, and
//! [`escape_bytes`].

use std::fmt::Write as _;

use compact_str::CompactString;
use fastrace::collector::{Config, ConsoleReporter};
use logforth::bridge::log::LogBridge;

/// Installs the logger and the span reporter.
///
/// A second call is a no-op (the global logger and the span reporter are
/// already installed).
pub fn init() {
    fastrace::set_reporter(ConsoleReporter, Config::default());

    let rustlog = logforth::filter::rustlog::RustLogFilterBuilder::from_default_env()
        .expect("invalid RUST_LOG")
        .build();

    let logger = logforth::builder()
        .filter(rustlog)
        .append(
            logforth::append::WithContext::new(logforth::append::Stderr::new())
                .context(logforth::context::fastrace::FastraceContext::new()),
        )
        .append(logforth::append::fastrace::FastraceEvent::new())
        .build();

    let _ = LogBridge::new(logger).try_install();
}

/// Reports every collected span before the process exits.
///
/// Without it, the last report cycle of spans never reaches the reporter.
pub fn flush() {
    fastrace::flush();
}

/// A root-span guard, reported on drop.
#[expect(missing_debug_implementations, reason = "`LocalParentGuard` is not `Debug`")]
pub struct TraceFrame {
    _guard: fastrace::local::LocalParentGuard,
    _root: fastrace::Span,
}

impl TraceFrame {
    /// Begins a root span for one frame.
    #[must_use]
    pub fn new(name: &'static str) -> Self {
        let root = fastrace::Span::root(name, fastrace::prelude::SpanContext::random());
        let guard = root.set_local_parent();
        Self {
            // `_guard` is declared first so it drops before `_root` (struct
            // fields drop in declaration order), popping the local parent
            // before the root span finishes.
            _guard: guard,
            _root: root,
        }
    }
}

/// Renders a byte slice as a compact, printable or escaped string.
#[must_use]
#[inline]
pub fn escape_bytes(bytes: &[u8]) -> CompactString {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        match b {
            0x1b => s.push_str("\\x1b"),
            b'\r' => s.push_str("\\r"),
            b'\n' => s.push_str("\\n"),
            b'\t' => s.push_str("\\t"),
            0x07 => s.push_str("\\a"),
            0x00 => s.push_str("\\0"),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7e => s.push(b as char),
            _ => {
                let _ = write!(s, "\\x{b:02x}");
            }
        }
    }
    s.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_ascii_passes_through() {
        assert_eq!(escape_bytes(b"abc 123 ~").as_str(), "abc 123 ~");
    }

    #[test]
    fn control_bytes_get_their_short_forms() {
        // The four a terminal log has to stay greppable: a raw `ESC` would
        // swallow the rest of the line in any terminal that renders it.
        assert_eq!(escape_bytes(b"\x1b[0m").as_str(), "\\x1b[0m");
        assert_eq!(escape_bytes(b"\r\n\t\x07\0").as_str(), "\\r\\n\\t\\a\\0");
    }

    #[test]
    fn a_backslash_is_escaped_so_the_output_round_trips() {
        assert_eq!(escape_bytes(b"\\\\").as_str(), "\\\\\\\\");
    }

    #[test]
    fn other_bytes_become_hex() {
        assert_eq!(escape_bytes(&[0xff, 0x80, 0x01]).as_str(), "\\xff\\x80\\x01");
    }

    #[test]
    fn multibyte_text_escapes_per_byte() {
        // "é" is two UTF-8 bytes; the escape is per byte, so the log stays
        // ASCII and a reader can still see the raw payload.
        assert_eq!(escape_bytes("é".as_bytes()).as_str(), "\\xc3\\xa9");
    }

    #[test]
    fn empty_input_stays_empty() {
        assert_eq!(escape_bytes(b"").as_str(), "");
    }
}
