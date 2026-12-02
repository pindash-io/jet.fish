// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! PTY / layout logging, gated by `JETFISH_LOG`, plus the fastrace span
//! plumbing. Log lines flow through the [`log`] facade; spans through
//! [`Trace::begin`].
//!
//! - `JETFISH_LOG=1`              -> logs to stderr.
//! - `JETFISH_LOG=/path/to/file`  -> logs to that file (created/truncated).
//! - unset / empty / `0`          -> disabled.

use std::fmt::Write as _;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use compact_str::CompactString;

static ENABLED: AtomicBool = AtomicBool::new(false);
static WRITER: OnceLock<Mutex<Box<dyn Write + Send>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

/// The `JETFISH_LOG` line sink.
#[derive(Debug)]
pub struct Log;

impl Log {
    /// Initialize the sink from `JETFISH_LOG` (idempotent). Also hands
    /// fastrace the reporter, so spans land in the same sink.
    pub fn init() {
        let raw = std::env::var("JETFISH_LOG").unwrap_or_default();
        let enabled = !raw.is_empty() && raw != "0";
        ENABLED.store(enabled, Ordering::Relaxed);
        if !enabled {
            return;
        }

        let _ = log::set_logger(&SinkLogger);
        log::set_max_level(log::LevelFilter::Trace);
        START.get_or_init(Instant::now);
        let writer: Box<dyn Write + Send> = if raw == "1" {
            Box::new(std::io::stderr())
        } else {
            match std::fs::File::create(&raw) {
                Ok(f) => {
                    println!("jetfish log: writing to {raw}");
                    Box::new(std::io::BufWriter::new(f))
                }
                Err(e) => {
                    println!(
                        "jetfish log: cannot open {raw}: {e}; falling back to \
                         stderr"
                    );
                    Box::new(std::io::stderr())
                }
            }
        };
        let _ = WRITER.set(Mutex::new(writer));

        fastrace::set_reporter(
            Reporter,
            fastrace::collector::Config::default()
                .report_interval(std::time::Duration::from_millis(50)),
        );
    }

    /// Whether logging is active.
    #[inline]
    #[must_use]
    pub fn enabled() -> bool {
        ENABLED.load(Ordering::Relaxed)
    }

    /// Report every collected span before the process exits. Without it the
    /// last `report_interval` of spans never reaches the sink.
    pub fn flush() {
        if Self::enabled() {
            fastrace::flush();
        }
    }

    /// Writes one line; no-op unless logging is on.
    #[inline]
    fn line(scope: &str, msg: &str) {
        if Self::enabled()
            && let Some(w) = WRITER.get()
            && let Ok(mut w) = w.lock()
        {
            let _ = writeln!(w, "[{:>8}ms] {scope} {msg}", elapsed_ms());
            let _ = w.flush();
        }
    }
}

/// The [`log`] facade sink: writes every record as a line, gated by
/// `JETFISH_LOG`.
struct SinkLogger;

impl log::Log for SinkLogger {
    fn enabled(&self, _metadata: &log::Metadata<'_>) -> bool {
        Log::enabled()
    }

    fn log(&self, record: &log::Record<'_>) {
        if Log::enabled() {
            Log::line(record.target(), &record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// A root-span guard, reported on drop. Type-erased because
/// `fastrace::LocalParentGuard` is not nameable.
#[allow(
    missing_debug_implementations,
    reason = "the guard wraps a type-erased fastrace span"
)]
pub struct TraceFrame {
    _guard: Option<Box<dyn std::any::Any>>,
    _root: Option<fastrace::Span>,
}

impl TraceFrame {
    /// Begin a root span for one frame; no-op when tracing is off.
    #[must_use]
    pub fn new(name: &'static str) -> Self {
        if !Log::enabled() {
            return Self {
                _guard: None,
                _root: None,
            };
        }
        let root = fastrace::Span::root(name, fastrace::prelude::SpanContext::random());
        let guard = root.set_local_parent();
        Self {
            // `_guard` is declared first so it drops before `_root` (struct
            // fields drop in declaration order), popping the local parent
            // before the root span finishes.
            _guard: Some(Box::new(guard)),
            _root: Some(root),
        }
    }
}

/// The fastrace reporter.
///
/// Spans and their events become log lines.
struct Reporter;

impl fastrace::collector::Reporter for Reporter {
    fn report(&mut self, spans: Vec<fastrace::collector::SpanRecord>) {
        if !Log::enabled() {
            return;
        }
        for span in &spans {
            let dur_ms = span.duration_ns as f64 / 1_000_000.0;
            let mut line = format!("span {} dur={dur_ms:.2}ms", span.name);
            for (k, v) in &span.properties {
                let _ = write!(line, " {k}={v}");
            }
            Log::line("trace", &line);
            for ev in &span.events {
                let mut eline = format!("  event {}", ev.name);
                for (k, v) in &ev.properties {
                    let _ = write!(eline, " {k}={v}");
                }
                Log::line("trace", &eline);
            }
        }
    }
}

/// Milliseconds since logging was first enabled.
fn elapsed_ms() -> u128 {
    START.get_or_init(Instant::now).elapsed().as_millis()
}

/// Render a byte slice as a compact, printable/escaped string.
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
