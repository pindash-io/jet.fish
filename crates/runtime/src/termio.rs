// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Calloop reader thread that watches every PTY master.

use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::{io, thread};

use calloop::channel::{Channel, Event as ChannelEvent, Sender};
use calloop::generic::Generic;
use calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction};
use jetfish_log::escape_bytes;
use rustix::io::{Errno, fcntl_dupfd_cloexec, read};

use crate::wake_throttle::{WakeSlot, WakeThrottle, notify};

/// A registration request sent from the main thread to the io thread.
struct Register {
    fd: OwnedFd,
    tx: mpsc::Sender<Vec<u8>>,
    wake: WakeSlot,
    exited: Arc<AtomicBool>,
    /// The engine id for `pty.out` logging.
    id: Option<u64>,
}

/// The read chunk size, which captures a full kernel buffer in one `read`.
const PTY_READ_CHUNK: usize = 16 * 1024;

/// The read chunk budget per callback, at most this many chunks, so one busy
/// PTY, `yes`, cannot starve the others' read sources.
const DRAIN_CHUNK_BUDGET: usize = 16; // 16 x 16 KiB = 256 KiB per window per turn

/// The sender into the shared io thread, created lazily on first registration.
static SENDER: OnceLock<Sender<Register>> = OnceLock::new();

fn sender() -> Sender<Register> {
    SENDER
        .get_or_init(|| {
            let (tx, rx) = calloop::channel::channel::<Register>();
            if let Err(e) = thread::Builder::new().name("termio".into()).spawn(move || {
                if let Err(e) = run(rx) {
                    log::error!(target: "termio", "termio thread exited with error: {e}");
                }
            }) {
                log::error!(target: "termio", "failed to spawn termio thread: {e}");
                // The failed spawn dropped `rx`, so a later `send` fails and
                // `register` reports it instead of blocking forever.
            }
            tx
        })
        .clone()
}

/// The IO thread's event loop.
///
/// Turns registration requests into `Generic` read sources for
/// each PTY master.
fn run(rx: Channel<Register>) -> calloop::Result<()> {
    let _span = jetfish_log::TraceFrame::new("termio");
    let mut event_loop: EventLoop<'_, ()> = EventLoop::try_new()?;
    let handle = event_loop.handle();
    let h = handle.clone();
    let signal = event_loop.get_signal();
    handle.insert_source(rx, move |event, (), ()| match event {
        ChannelEvent::Msg(req) => insert_pty(&h, req),
        ChannelEvent::Closed => signal.stop(),
    })?;
    let mut data = ();
    event_loop.run(None, &mut data, |_| {})
}

/// Inserts one PTY master as a level-triggered read source.
fn insert_pty<'l>(handle: &LoopHandle<'l, ()>, req: Register) {
    let Register { fd, tx, wake, exited, id } = req;
    let weak = handle.downgrade();
    let throt = WakeThrottle::new(wake);

    let source = Generic::new(fd, Interest::READ, Mode::Level);
    if let Err(e) = handle.insert_source(source, move |_, fd, ()| {
        let Some(loop_handle) = weak.upgrade() else {
            return Ok(PostAction::Continue);
        };
        let action = drain_master(fd.as_fd(), id, &exited, &tx, &throt, &loop_handle);
        if matches!(action, PostAction::Remove) {
            throt.disarm(&loop_handle);
        }
        Ok(action)
    }) {
        log::error!(target: "termio", "failed to insert PTY source eng={id:?}: {e}");
    }
}

/// Drains one PTY master read round, returning the source's next action.
fn drain_master(
    fd: BorrowedFd<'_>,
    id: Option<u64>,
    exited: &AtomicBool,
    tx: &mpsc::Sender<Vec<u8>>,
    throttle: &Rc<WakeThrottle>,
    handle: &LoopHandle<'_, ()>,
) -> PostAction {
    let mut buf = [0_u8; PTY_READ_CHUNK];
    let mut woke = false;
    for _ in 0..DRAIN_CHUNK_BUDGET {
        match read(fd, &mut buf) {
            Ok(0) => return mark_exit(id, exited, &throttle.wake, "EOF"),
            Ok(n) => {
                if let Some(id) = id {
                    log::info!(target: "pty.out", "eng={id} {n} bytes: {}", escape_bytes(&buf[..n]));
                }
                if tx.send(buf[..n].to_vec()).is_err() {
                    return PostAction::Remove;
                }
                woke = true;
            }
            // Non-blocking fd: nothing left to read this round.
            Err(Errno::AGAIN) => {
                if woke {
                    throttle.wake(handle);
                }
                return PostAction::Continue;
            }
            // Linux reports the slave-close hangup as EIO, not EOF.
            Err(Errno::IO) => return mark_exit(id, exited, &throttle.wake, "EIO"),
            // A signal interrupted the read, e.g. SIGWINCH, retry.
            Err(Errno::INTR) => continue,
            Err(e) => {
                log::error!(target: "pty.err", "eng={id:?} read err={e:?}");
                return PostAction::Remove;
            }
        }
    }
    // Budget exhausted but the fd is still readable: wake once and yield so
    // the other windows' sources get a turn in this poll cycle.
    if woke {
        throttle.wake(handle);
    }
    PostAction::Continue
}

/// Marks the shell as exited.
///
/// Wakes the host and drops the source.
fn mark_exit(id: Option<u64>, exited: &AtomicBool, wake: &WakeSlot, kind: &str) -> PostAction {
    log::info!(target: "pty.eof", "eng={id:?} {kind} (shell exited)");
    exited.store(true, Ordering::Release);
    notify(wake);
    PostAction::Remove
}

/// Registers a PTY master with the reader thread, duplicating it.
///
/// Returns the receiver and the exit flag.
pub fn register(
    master: &impl AsFd,
    wake: WakeSlot,
    id: Option<u64>,
) -> io::Result<(mpsc::Receiver<Vec<u8>>, Arc<AtomicBool>)> {
    let fd = fcntl_dupfd_cloexec(master, 3)?;
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let exited = Arc::new(AtomicBool::new(false));
    sender()
        .send(Register { fd, tx, wake, exited: exited.clone(), id })
        .map_err(|e| io::Error::new(io::ErrorKind::BrokenPipe, e))?;
    Ok((rx, exited))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::thread;
    use std::time::{Duration, Instant};

    use rustix::termios::Winsize;

    use super::*;
    use crate::pty::{PtyConfig, spawn};

    /// Accumulates chunks from `rx` until `needle` appears, the channel
    /// disconnects, shell exited, or the deadline passes.
    fn collect_until(rx: &mpsc::Receiver<Vec<u8>>, needle: &str, timeout: Duration) -> String {
        let deadline = Instant::now() + timeout;
        let mut out = Vec::new();
        loop {
            if String::from_utf8_lossy(&out).contains(needle) {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match rx.recv_timeout(remaining) {
                Ok(chunk) => out.extend_from_slice(&chunk),
                Err(mpsc::RecvTimeoutError::Timeout)
                | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// Multiple windows share one termio reader thread. Each must read only
    /// its own PTY, write to its own shell, and flip its own `exited` flag.
    #[test]
    fn multiple_windows_write_and_read_independently() {
        let n = 3;
        let mut windows = Vec::new();
        for i in 0..n {
            // Each shell echoes a unique tag, then reads one line and echoes
            // it back prefixed by that tag, then exits.
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.arg("-c").arg(format!("echo w{i}; IFS= read -r x; echo w{i}:$x"));
            let config = PtyConfig {
                winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
                cwd: None,
                command: None,
            };
            let Ok((master, child)) = spawn(&config, cmd) else {
                println!("no pseudo-terminal available; skipping");
                return;
            };
            let (rx, exited) =
                register(&master, Arc::new(Mutex::new(None)), Some(u64::try_from(i).unwrap()))
                    .unwrap();
            windows.push((master, child, rx, exited, i));
        }

        // 1. Each window's startup echo carries only its own tag.
        for (_, _, rx, _, i) in &windows {
            let out = collect_until(rx, &format!("w{i}"), Duration::from_secs(5));
            assert!(
                out.contains(&format!("w{i}")),
                "window {i} did not see its startup echo: {out:?}"
            );
            for j in 0..n {
                if j != *i {
                    assert!(
                        !out.contains(&format!("w{j}")),
                        "window {i} saw window {j}'s output: {out:?}"
                    );
                }
            }
        }

        // 2. Write a unique line to each master; the shell echoes it back
        //    with its own tag, proving the write/read path is per-window.
        for (master, _, rx, _, i) in &mut windows {
            rustix::io::write(&*master, format!("hello-{i}\n").as_bytes()).unwrap();
            let out = collect_until(rx, &format!("w{i}:hello-{i}"), Duration::from_secs(5));
            assert!(
                out.contains(&format!("w{i}:hello-{i}")),
                "window {i} did not echo its input: {out:?}"
            );
        }

        // 3. After the read+echo each shell exits; its exit flag flips
        //    independently without disturbing the others.
        let deadline = Instant::now() + Duration::from_secs(5);
        for (_, child, _, exited, i) in &windows {
            while !exited.load(Ordering::Relaxed) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(exited.load(Ordering::Relaxed), "window {i} exit was not observed");
            // Reap the zombie so the test leaves no defunct children.
            if let Some(pid) = i32::try_from(*child).ok().and_then(rustix::process::Pid::from_raw) {
                let _ = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG);
            }
        }
    }

    /// Busy window, an infinite producer must not starve the others sharing
    /// the termio reader, the drain yields after [`DRAIN_CHUNK_BUDGET`] chunks.
    #[test]
    fn busy_window_does_not_block_other_windows_reads() {
        // A: `yes` streams forever, never hits EAGAIN.
        let mut a = std::process::Command::new("/bin/sh");
        a.arg("-c").arg("yes");
        let config = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd: None,
            command: None,
        };
        let (master_a, child_a) = spawn(&config, a).unwrap();
        let (rx_a, _) = register(&master_a, Arc::new(Mutex::new(None)), Some(0)).unwrap();

        // B: one-shot marker.
        let mut b = std::process::Command::new("/bin/sh");
        b.arg("-c").arg("echo markerB");
        let (master_b, child_b) = spawn(&config, b).unwrap();
        let (rx_b, _) = register(&master_b, Arc::new(Mutex::new(None)), Some(1)).unwrap();

        // Poll both: drain A so its unbounded channel does not grow without
        // bound, and watch for B's marker. B must arrive promptly even
        // though A never stops writing.
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut b_out = Vec::new();
        loop {
            while rx_a.try_recv().is_ok() {}
            match rx_b.try_recv() {
                Ok(chunk) => {
                    b_out.extend_from_slice(&chunk);
                    if String::from_utf8_lossy(&b_out).contains("markerB") {
                        break;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let b_text = String::from_utf8_lossy(&b_out).into_owned();
        assert!(b_text.contains("markerB"), "window B was starved by window A: {b_text:?}");

        // Clean up: kill A's session, the `yes` child lives in the shell's process
        // group, then reap both direct children.
        if let Some(pid) = i32::try_from(child_a).ok().and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        for child in [child_a, child_b] {
            if let Some(pid) = i32::try_from(child).ok().and_then(rustix::process::Pid::from_raw) {
                let _ = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG);
            }
        }
    }
}
