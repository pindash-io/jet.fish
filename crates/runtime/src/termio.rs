// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Calloop reader thread that watches every PTY master.

use std::cell::Cell;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::{io, thread};

use calloop::channel::{Channel, Event as ChannelEvent, Sender};
use calloop::generic::Generic;
use calloop::ping::{PingSource, make_ping};
use calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction, RegistrationToken};
use rustix::io::{Errno, fcntl_dupfd_cloexec, read};

use crate::pty::PtyResume;
use crate::wake_throttle::{WakeSlot, WakeThrottle, notify};

/// Read buffer per syscall (kernel returns however many bytes are ready).
const PTY_READ_CHUNK: usize = 16 * 1024;

/// Reads per callback before yielding back to the event loop.
const DRAIN_CHUNK_BUDGET: usize = 32;

/// `EAGAIN` retries bridging the 1 KiB refill gap (µs writer refill vs ms event-loop sleep).
const SPIN_MAX: usize = 16;

/// High watermark: pause PTY reads once queued bytes reach 4 MiB.
const HIGH_WATERMARK: usize = 4 * 1024 * 1024;

/// Low watermark: resume PTY reads once queued bytes drain to 2 MiB or below.
pub(crate) const LOW_WATERMARK: usize = HIGH_WATERMARK / 2;

/// Lazily-initialized sender to the io thread.
static SENDER: OnceLock<Sender<Register>> = OnceLock::new();

/// A registration request from the main thread.
struct Register {
    fd: OwnedFd,
    tx: mpsc::Sender<Vec<u8>>,
    wake: WakeSlot,
    in_flight: Arc<AtomicUsize>,
    exited: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    ping_src: PingSource,
    /// The engine id for `pty.out` logging.
    id: Option<u64>,
}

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
            }
            tx
        })
        .clone()
}

/// Runs the io thread's event loop; each registration inserts a PTY source.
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

/// Removes both window sources and disarms its wake throttle.
fn teardown_window(
    handle: &LoopHandle<'_, ()>,
    throttle: &Rc<WakeThrottle>,
    pty_token: &Cell<Option<RegistrationToken>>,
    ping_token: &Cell<Option<RegistrationToken>>,
) {
    throttle.disarm(handle);
    if let Some(tok) = pty_token.take() {
        handle.remove(tok);
    }
    if let Some(tok) = ping_token.take() {
        handle.remove(tok);
    }
}

/// Inserts a PTY read source and its per-window ping source.
fn insert_pty<'l>(handle: &LoopHandle<'l, ()>, req: Register) {
    let Register { fd, tx, wake, in_flight, exited, paused, closed, ping_src, id } = req;
    let throt = WakeThrottle::new(wake);
    let pty_token: Rc<Cell<Option<RegistrationToken>>> = Rc::new(Cell::new(None));
    let ping_token: Rc<Cell<Option<RegistrationToken>>> = Rc::new(Cell::new(None));

    // Clones moved into the read-source callback.
    let tx_pty = tx.clone();
    let in_flight_pty = Arc::clone(&in_flight);
    let paused_pty = Arc::clone(&paused);
    let throt_pty = Rc::clone(&throt);
    let pty_tok_read = Rc::clone(&pty_token);
    let ping_tok_read = Rc::clone(&ping_token);

    // Clones moved into the ping-source callback.
    let in_flight_ping = Arc::clone(&in_flight);
    let paused_ping = Arc::clone(&paused);
    let pty_tok_ping = Rc::clone(&pty_token);
    let ping_tok_ping = Rc::clone(&ping_token);

    // Ping source: re-enables the read source after a watermark pause, or
    // removes both sources when `PtyResume` drops.
    let weak_ping = handle.downgrade();
    match handle.insert_source(ping_src, move |(), (), ()| {
        let Some(h) = weak_ping.upgrade() else {
            return;
        };
        if closed.load(Ordering::Acquire) {
            teardown_window(&h, &throt, &pty_tok_ping, &ping_tok_ping);
            return;
        }
        if in_flight_ping.load(Ordering::Acquire) < HIGH_WATERMARK {
            paused_ping.store(false, Ordering::Release);
            if let Some(tok) = pty_tok_ping.get() {
                let _ = h.enable(&tok);
            }
        }
    }) {
        Ok(reg_ping) => {
            ping_token.set(Some(reg_ping));
        }
        Err(e) => {
            log::error!(target: "termio", "failed to insert ping source eng={id:?} error={e}");
            return;
        }
    }

    // Read source: forwards chunks and pauses itself in place at the watermark.
    let weak_pty = handle.downgrade();
    let source = Generic::new(fd, Interest::READ, Mode::Level);
    match handle.insert_source(source, move |_, fd, ()| {
        let Some(h) = weak_pty.upgrade() else {
            return Ok(PostAction::Continue);
        };
        let action = drain_master(
            fd.as_fd(),
            id,
            &exited,
            &tx_pty,
            &in_flight_pty,
            &paused_pty,
            &pty_tok_read,
            &throt_pty,
            &h,
        );
        if matches!(action, PostAction::Remove) {
            throt_pty.disarm(&h);
            // Calloop removes this read source via `PostAction::Remove`; clear
            // its slot first so teardown only removes the paired ping source.
            pty_tok_read.set(None);
            if let Some(tok) = ping_tok_read.take() {
                h.remove(tok);
            }
        }
        Ok(action)
    }) {
        Ok(reg_pty) => {
            pty_token.set(Some(reg_pty));
        }
        Err(e) => {
            log::error!(target: "termio", "failed to insert PTY source eng={id:?} error={e}");
            if let Some(tok) = ping_token.take() {
                handle.remove(tok);
            }
        }
    }
}

/// Forwards one chunk, pausing the read source at the high watermark.
#[allow(
    clippy::too_many_arguments,
    reason = "send needs chunk, byte counter, channel, token and throttle"
)]
fn send_chunk(
    chunk: Vec<u8>,
    woke: &mut bool,
    in_flight: &AtomicUsize,
    tx: &mpsc::Sender<Vec<u8>>,
    paused: &AtomicBool,
    pty_token: &Cell<Option<RegistrationToken>>,
    throttle: &Rc<WakeThrottle>,
    handle: &LoopHandle<'_, ()>,
) -> Option<PostAction> {
    let len = chunk.len();
    let prev = in_flight.fetch_add(len, Ordering::AcqRel);
    if tx.send(chunk).is_err() {
        in_flight.fetch_sub(len, Ordering::AcqRel);
        return Some(PostAction::Remove);
    }
    *woke = true;
    if prev >= HIGH_WATERMARK.saturating_sub(len) {
        paused.store(true, Ordering::Release);
        if let Some(tok) = pty_token.get() {
            let _ = handle.disable(&tok);
        }
        // The consumer may drain below `LOW_WATERMARK` mid-pause; resume
        // immediately so the source is not stranded.
        if in_flight.load(Ordering::Acquire) <= LOW_WATERMARK
            && paused.compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire).is_ok()
            && let Some(tok) = pty_token.get()
        {
            let _ = handle.enable(&tok);
        }
        throttle.wake(handle);
        return Some(PostAction::Continue);
    }
    None
}

/// Drains one read round, returning the source's next action.
#[allow(
    clippy::too_many_arguments,
    reason = "read loop needs fd, flags, channel, token and throttle"
)]
fn drain_master(
    fd: BorrowedFd<'_>,
    id: Option<u64>,
    exited: &AtomicBool,
    tx: &mpsc::Sender<Vec<u8>>,
    in_flight: &AtomicUsize,
    paused: &AtomicBool,
    pty_token: &Cell<Option<RegistrationToken>>,
    throttle: &Rc<WakeThrottle>,
    handle: &LoopHandle<'_, ()>,
) -> PostAction {
    let mut buf = [0_u8; PTY_READ_CHUNK];
    let mut woke = false;
    let mut reads = 0_usize;
    let mut spins = 0_usize;

    while reads < DRAIN_CHUNK_BUDGET {
        match read(fd, &mut buf) {
            Ok(0) => return mark_exit(id, exited, &throttle.wake, "EOF"),
            Ok(n) => {
                reads += 1;
                spins = 0;
                if let Some(act) = send_chunk(
                    buf[..n].to_vec(),
                    &mut woke,
                    in_flight,
                    tx,
                    paused,
                    pty_token,
                    throttle,
                    handle,
                ) {
                    return act;
                }
            }
            Err(Errno::AGAIN) if woke && spins < SPIN_MAX => {
                spins += 1;
                std::hint::spin_loop();
                continue;
            }
            Err(Errno::AGAIN) => {
                if woke {
                    throttle.wake(handle);
                }
                return PostAction::Continue;
            }
            Err(Errno::IO) => return mark_exit(id, exited, &throttle.wake, "EIO"),
            Err(Errno::INTR) => continue,
            Err(e) => {
                log::error!(target: "pty.err", "eng={id:?} read err={e:?}");
                return PostAction::Remove;
            }
        }
    }
    if woke {
        throttle.wake(handle);
    }
    PostAction::Continue
}

/// Marks the shell as exited.
fn mark_exit(id: Option<u64>, exited: &AtomicBool, wake: &WakeSlot, kind: &str) -> PostAction {
    log::info!(target: "pty.eof", "eng={id:?} {kind} (shell exited)");
    exited.store(true, Ordering::Release);
    notify(wake);
    PostAction::Remove
}

/// Registers a PTY master with the reader thread.
///
/// Returns the receiver, exit flag, and teardown/resume handle.
pub fn register(
    master: &impl AsFd,
    wake: WakeSlot,
    id: Option<u64>,
) -> io::Result<(mpsc::Receiver<Vec<u8>>, Arc<AtomicBool>, PtyResume)> {
    let fd = fcntl_dupfd_cloexec(master, 3)?;
    let (ping, ping_src) = make_ping()?;
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let exited = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let closed = Arc::new(AtomicBool::new(false));
    sender()
        .send(Register {
            fd,
            tx,
            wake,
            in_flight: Arc::clone(&in_flight),
            exited: Arc::clone(&exited),
            paused: Arc::clone(&paused),
            closed: Arc::clone(&closed),
            ping_src,
            id,
        })
        .map_err(|e| io::Error::new(io::ErrorKind::BrokenPipe, e))?;
    Ok((rx, exited, PtyResume { in_flight, paused, closed, ping: Some(ping) }))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::thread;
    use std::time::{Duration, Instant};

    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use rustix::termios::Winsize;

    use super::*;
    use crate::pty::{PtyConfig, spawn};

    /// Accumulates chunks until `needle`, disconnect, exit, or deadline.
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

    #[test]
    fn pty_master_read_is_nonblocking_after_fcntl() {
        use crate::pty::open_pty;
        let (master, _slave) = open_pty().expect("open pty");
        fcntl_setfl(&master, fcntl_getfl(&master).expect("getfl") | OFlags::NONBLOCK)
            .expect("setfl");
        let mut buf = [0_u8; 16];
        match read(&master, &mut buf) {
            Err(Errno::AGAIN) => {}
            Ok(n) => panic!("read returned {n} bytes, expected EAGAIN (fd still blocking)"),
            Err(e) => panic!("unexpected read error: {e:?}"),
        }
    }

    /// Each window reads its own PTY and flips its own exited flag.
    #[test]
    fn multiple_windows_write_and_read_independently() {
        let n = 3;
        let mut windows = Vec::new();
        for i in 0..n {
            // Each shell echoes its unique tag back, then exits.
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.arg("-c").arg(format!("echo w{i}; IFS= read -r x; echo w{i}:$x"));
            let config = PtyConfig {
                winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
                cwd: None,
                command: None,
                term_program: "jetfish",
                term_program_version: "0.1.0",
            };
            let Ok((master, child)) = spawn(&config, cmd) else {
                println!("no pseudo-terminal available; skipping");
                return;
            };
            let (rx, exited, resume) =
                register(&master, Arc::new(Mutex::new(None)), Some(u64::try_from(i).unwrap()))
                    .unwrap();
            // Keep `resume` alive: dropping it tears the reader down.
            windows.push((master, child, rx, exited, resume, i));
        }

        // 1. Each window's startup echo carries only its own tag.
        for (_, _, rx, _, _, i) in &windows {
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

        // 2. Each shell echoes its own tag back, proving per-window I/O.
        for (master, _, rx, _, _, i) in &mut windows {
            rustix::io::write(&*master, format!("hello-{i}\n").as_bytes()).unwrap();
            let out = collect_until(rx, &format!("w{i}:hello-{i}"), Duration::from_secs(5));
            assert!(
                out.contains(&format!("w{i}:hello-{i}")),
                "window {i} did not echo its input: {out:?}"
            );
        }

        // 3. Each shell's exit flag flips independently.
        let deadline = Instant::now() + Duration::from_secs(5);
        for (_, child, _, exited, _, i) in &windows {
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

    /// A busy window must not starve others; the drain yields.
    #[test]
    fn busy_window_does_not_block_other_windows_reads() {
        // A: `yes` streams forever, never hits EAGAIN.
        let mut a = std::process::Command::new("/bin/sh");
        a.arg("-c").arg("yes");
        let config = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd: None,
            command: None,
            term_program: "jetfish",
            term_program_version: "0.1.0",
        };
        let (master_a, child_a) = spawn(&config, a).unwrap();
        let (rx_a, _, _resume_a) =
            register(&master_a, Arc::new(Mutex::new(None)), Some(0)).unwrap();

        // B: one-shot marker.
        let mut b = std::process::Command::new("/bin/sh");
        b.arg("-c").arg("echo markerB");
        let (master_b, child_b) = spawn(&config, b).unwrap();
        let (rx_b, _, _resume_b) =
            register(&master_b, Arc::new(Mutex::new(None)), Some(1)).unwrap();

        // Drain A's bounded channel and watch B's marker; B arrives promptly.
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

        // Clean up: kill A's session, then reap both children.
        if let Some(pid) = i32::try_from(child_a).ok().and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        for child in [child_a, child_b] {
            if let Some(pid) = i32::try_from(child).ok().and_then(rustix::process::Pid::from_raw) {
                let _ = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG);
            }
        }
    }

    /// Dropping the handle tears down a backpressured reader (no leak).
    #[test]
    fn dropping_resume_tears_down_paused_reader() {
        // `yes` fills the bounded channel, forcing the reader to self-disable.
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.arg("-c").arg("yes");
        let config = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd: None,
            command: None,
            term_program: "jetfish",
            term_program_version: "0.1.0",
        };
        let Ok((master, child)) = spawn(&config, cmd) else {
            println!("no pseudo-terminal available; skipping");
            return;
        };
        let (rx, _exited, resume) = register(&master, Arc::new(Mutex::new(None)), Some(0)).unwrap();

        // Let the channel fill (64 x 16 KiB) so the reader parks a chunk and
        // self-disables; without the DropGuard this paused reader leaks.
        thread::sleep(Duration::from_millis(100));
        drop(resume);

        // Drain the buffered chunks, then expect `Disconnected`.
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    assert!(Instant::now() < deadline, "reader was not torn down on drop");
                }
            }
        }

        if let Some(pid) = i32::try_from(child).ok().and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            let _ = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG);
        }
    }
}
