// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! End-to-end: `tcsetwinsize` on the PTY master must deliver SIGWINCH to the
//! child with the new cell size.

use std::os::fd::{AsFd, OwnedFd};

/// Owns the shell + PTY master; on drop the master closes first.
struct ChildGuard {
    master: Option<OwnedFd>,
    pid: u32,
}

impl AsFd for ChildGuard {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.master.as_ref().expect("master is open during the test").as_fd()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        use rustix::process::{Pid, Signal, WaitOptions, kill_process, waitpid};

        // Close the master: the slave hits EOF and the child exits itself.
        self.master.take();

        // Reap the child, giving it a moment to exit before SIGKILL.
        let Ok(raw) = i32::try_from(self.pid) else {
            panic!("pid {} does not fit in i32", self.pid);
        };
        let Some(pid) = Pid::from_raw(raw) else {
            return;
        };
        for _ in 0..100 {
            if waitpid(Some(pid), WaitOptions::NOHANG).is_ok_and(|r| r.is_some()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = kill_process(pid, Signal::KILL);
    }
}

/// Spawns the child over a PTY, or `None` when there is no pseudo-terminal.
fn spawn_child(cmd: std::process::Command) -> Option<ChildGuard> {
    let config = jetfish_runtime::pty::PtyConfig {
        winsize: rustix::termios::Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
        cwd: None,
        command: None,
        term_program: "jetfish",
        term_program_version: "0.1.0",
    };
    match jetfish_runtime::pty::spawn(&config, cmd) {
        Ok((master, pid)) => Some(ChildGuard { master: Some(master), pid }),
        Err(e) if e.raw_os_error() == Some(libc::ENXIO) => {
            println!("no pseudo-terminal available; skipping: {e}");
            None
        }
        Err(e) => panic!("spawn child: {e}"),
    }
}

fn read_until(fd: &impl AsFd, marker: &str, timeout: std::time::Duration) -> Option<String> {
    let start = std::time::Instant::now();
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 256];
    while start.elapsed() < timeout {
        match rustix::io::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                // Return once the marker appears; markers are ASCII, so compare bytes.
                let tail = buf.len().saturating_sub(n + marker.len() - 1);
                if buf[tail..].windows(marker.len()).any(|w| w == marker.as_bytes()) {
                    return Some(String::from_utf8_lossy(&buf).into_owned());
                }
            }
            Err(rustix::io::Errno::AGAIN) => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(_) => break,
        }
    }
    if buf.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

#[test]
fn resize_sends_sigwinch_with_new_size() {
    // Child traps WINCH and reports its size; stays alive for the signal.
    let child_cmd = "trap 'stty size' WINCH; echo READY; while read line; do :; done";
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", child_cmd]);
    let Some(child) = spawn_child(cmd) else {
        return;
    };

    // Wait for the child to signal readiness.
    let ready = read_until(&child, "READY", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(ready.contains("READY"), "child ready: {ready:?}");

    // Simulate `term::resize`'s SIGWINCH: a new winsize on the master.
    let ws = rustix::termios::Winsize {
        ws_row: 40,
        ws_col: 120,
        ws_xpixel: 120 * 8,
        ws_ypixel: 40 * 16,
    };
    rustix::termios::tcsetwinsize(&child, ws).expect("tcsetwinsize");

    // The trap prints "40 120".
    let out = read_until(&child, "120", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(
        out.contains("40 120") || out.contains("120 40"),
        "child received SIGWINCH with the new size: {out:?}"
    );
}

#[test]
fn resize_with_in_band_resize_still_updates_kernel_winsize() {
    use jetfish_cell::CellScreen;
    use jetfish_engine::Geometry;
    use jetfish_geometry::{Font, Grid};
    use jetfish_term::{CellTerm, CellTermExt};

    // The child reports its size, so the test sees the kernel winsize.
    let child_cmd = "trap 'stty size' WINCH; echo READY; while read line; do :; done";
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", child_cmd]);
    let Some(child) = spawn_child(cmd) else {
        return;
    };

    let ready = read_until(&child, "READY", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(ready.contains("READY"), "child ready: {ready:?}");

    // In-band resize must still update the kernel winsize.
    let pty = child.as_fd().try_clone_to_owned().expect("dup master fd");
    let mut state = CellScreen::new(Grid::new(80, 24));
    state.set_cell_size(17, 36);
    let (tx, pty_rx) = std::sync::mpsc::channel();
    let mut term = CellTerm(jetfish_runtime::Term::<_, CellTermExt> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx,
        pty,
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: std::sync::Arc::new(std::sync::Mutex::new(None)),
        exited: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt::new(Font { size: 14.0, scale_factor: 2.0, ..Default::default() }),
    });
    let _ = tx; // keep the channel alive (no reader writes in this test)

    // Enter the alt screen and enable `DEC 2048` in-band resize.
    term.0.parser.advance(&mut term.0.state, b"\x1b[?1049h\x1b[?2048h");

    // Resize to 120×40 cells, cell is 17×36 physical px at scale 2.
    term.resize(glam::Vec2::new(120.0 * 17.0, 40.0 * 36.0));

    // Match "40 120", not the in-band `48;40;120;…t`.
    let out = read_until(&child, "40 120", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(
        out.contains("40 120") || out.contains("120 40"),
        "child received SIGWINCH with the new size: {out:?}"
    );
}

#[test]
fn child_stdio_is_the_controlling_terminal() {
    // stdin must be the controlling terminal.
    let child_cmd = "tty; test -t 0 && echo STDIN_TTY; echo READY";
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", child_cmd]);
    let Some(child) = spawn_child(cmd) else {
        return;
    };

    let out = read_until(&child, "READY", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(!out.contains("not a tty"), "child has a controlling terminal: {out:?}");
    assert!(out.contains("STDIN_TTY"), "stdin is a tty: {out:?}");
}

#[test]
fn foreground_job_receives_sigwinch() {
    // SIGWINCH lands on the foreground group — the child here; a shell's own
    // job control (`tcsetpgrp`) is out of the PTY's scope.
    let child_cmd = "trap 'echo JOB_WINCH' WINCH; echo READY; while read line; do :; done";
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", child_cmd]);
    let Some(child) = spawn_child(cmd) else {
        return;
    };

    let ready = read_until(&child, "READY", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(ready.contains("READY"), "job ready: {ready:?}");

    let ws = rustix::termios::Winsize {
        ws_row: 40,
        ws_col: 120,
        ws_xpixel: 120 * 8,
        ws_ypixel: 40 * 16,
    };
    rustix::termios::tcsetwinsize(&child, ws).expect("tcsetwinsize");

    let out =
        read_until(&child, "JOB_WINCH", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(out.contains("JOB_WINCH"), "foreground job process group received SIGWINCH: {out:?}");
}

#[test]
fn fish_foreground_job_receives_sigwinch() {
    // Verify fish forwards SIGWINCH to a foreground job; skip when fish is absent.
    let Some(fish) = ["/opt/homebrew/bin/fish", "/usr/local/bin/fish", "/usr/bin/fish"]
        .into_iter()
        .find(|p| std::path::Path::new(p).is_file())
    else {
        println!("fish not installed; skipping");
        return;
    };
    let child_cmd =
        "bash -c 'trap \"echo JOB_WINCH\" WINCH; echo READY; while read line; do :; done'";
    let mut cmd = std::process::Command::new(fish);
    cmd.args(["-c", child_cmd]);
    let Some(child) = spawn_child(cmd) else {
        return;
    };

    let ready = read_until(&child, "READY", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(ready.contains("READY"), "job ready: {ready:?}");

    let ws = rustix::termios::Winsize {
        ws_row: 40,
        ws_col: 120,
        ws_xpixel: 120 * 8,
        ws_ypixel: 40 * 16,
    };
    rustix::termios::tcsetwinsize(&child, ws).expect("tcsetwinsize");

    let out =
        read_until(&child, "JOB_WINCH", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(out.contains("JOB_WINCH"), "fish foreground job received SIGWINCH: {out:?}");
}

/// Closing the master exits the read-loop child on its own, without SIGKILL.
#[test]
fn child_exits_when_the_master_closes() {
    use rustix::process::{Pid, Signal, WaitOptions, kill_process, waitpid};

    let child_cmd = "echo READY; while read line; do :; done";
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", child_cmd]);
    let config = jetfish_runtime::pty::PtyConfig {
        winsize: rustix::termios::Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
        cwd: None,
        command: None,
        term_program: "jetfish",
        term_program_version: "0.1.0",
    };
    let Ok((master, child_pid)) = jetfish_runtime::pty::spawn(&config, cmd) else {
        println!("no pseudo-terminal available; skipping");
        return;
    };

    let ready = read_until(&master, "READY", std::time::Duration::from_secs(5)).unwrap_or_default();
    assert!(ready.contains("READY"), "child ready: {ready:?}");

    // Close the master: the slave hits EOF and the child's read loop exits.
    drop(master);

    // Reap the child and assert a normal, signal-free exit.
    let Ok(raw) = i32::try_from(child_pid) else {
        panic!("pid {child_pid} does not fit in i32");
    };
    let Some(pid) = Pid::from_raw(raw) else {
        panic!("invalid child pid");
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match waitpid(Some(pid), WaitOptions::NOHANG) {
            Ok(Some((_, status))) => {
                // The child exits on its own, never via SIGKILL.
                assert!(
                    status.terminating_signal() != Some(libc::SIGKILL),
                    "child exited on master close without the SIGKILL fallback: {status:?}"
                );
                return;
            }
            Ok(None) | Err(_) => {
                if std::time::Instant::now() >= deadline {
                    let _ = kill_process(pid, Signal::KILL);
                    panic!("child did not exit when the master closed");
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
}
