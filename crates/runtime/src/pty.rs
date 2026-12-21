// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! PTY and shell spawn over `rustix`.

use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use compact_str::CompactString;
use rustix::fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl, open};
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::setsid;
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{
    ControlModes, InputModes, LocalModes, OptionalActions, OutputModes, SpecialCodeIndex, Termios,
    Winsize, tcgetattr, tcsetattr, tcsetwinsize,
};

/// The spawn configuration a child needs beyond the command itself.
#[derive(Clone, Copy, Debug)]
pub struct PtyConfig<'a> {
    /// The initial terminal size in rows/cols. Pixel dims are 0 until the first
    /// resize; the engine sets them from the real cell size.
    pub winsize: Winsize,
    /// The working directory for the child shell.
    pub cwd: Option<&'a Path>,
    /// The command, program + args to run instead of the shell.
    pub command: Option<&'a [CompactString]>,
}

/// Opens a PTY pair, master + slave, both `O_NOCTTY`.
///
/// `ENXIO` means the OS has no pseudo-terminal, typically a sandbox without
/// `/dev/ptmx`.
pub fn open_pty() -> io::Result<(OwnedFd, OwnedFd)> {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    // `posix_openpt` has no `O_CLOEXEC` on macOS; set it via fcntl everywhere.
    fcntl_setfd(&master, FdFlags::CLOEXEC)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let slave_path = ptsname(&master, Vec::new())?;
    let slave = open(&slave_path, OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC, Mode::empty())?;
    Ok((master, slave))
}

/// Returns the cooked, canonical defaults, like `stty sane`.
///
/// Explicitly clears `ISTRIP` so bit 7 is never stripped from UTF-8 bytes.
fn apply_sane_termios(t: &mut Termios) {
    t.input_modes
        .remove(InputModes::ISTRIP | InputModes::INLCR | InputModes::IGNCR | InputModes::IXOFF);
    t.input_modes.insert(InputModes::BRKINT | InputModes::ICRNL | InputModes::IXON);
    apply_utf8_input(t);
    t.output_modes.insert(OutputModes::OPOST | OutputModes::ONLCR);
    t.local_modes.insert(
        LocalModes::ICANON
            | LocalModes::ECHO
            | LocalModes::ECHOE
            | LocalModes::ECHOCTL
            | LocalModes::ISIG
            | LocalModes::IEXTEN,
    );
    t.control_modes.insert(ControlModes::CREAD | ControlModes::HUPCL);
    t.special_codes[SpecialCodeIndex::VERASE] = 0x7f; // DEL
    t.special_codes[SpecialCodeIndex::VINTR] = 0x03; // Ctrl-C
    t.special_codes[SpecialCodeIndex::VQUIT] = 0x1c; // Ctrl-\
    t.special_codes[SpecialCodeIndex::VEOF] = 0x04; // Ctrl-D
    t.special_codes[SpecialCodeIndex::VKILL] = 0x15; // Ctrl-U
    t.special_codes[SpecialCodeIndex::VSUSP] = 0x1a; // Ctrl-Z
}

/// Returns the `IUTF8` input-mode bit, `0x4000`.
///
/// Canonical-mode erase stays UTF-8 aware. FreeBSD needs the raw bit; `None`
/// where the bit is absent.
const fn utf8_input_bit() -> Option<InputModes> {
    Some(cfg_select! {
        any(target_os = "linux", target_os = "macos") => InputModes::IUTF8,
        target_os = "freebsd" => InputModes::from_bits_retain(0x0000_4000),
        _ => return None,
    })
}

fn apply_utf8_input(t: &mut Termios) {
    let Some(bit) = utf8_input_bit() else {
        return;
    };
    t.input_modes.insert(bit);
}

/// Spawns `cmd` over a PTY at `config.winsize`. The slave starts in sane
/// cooked, canonical mode with the standard control chars restored.
pub fn spawn(config: &PtyConfig<'_>, mut cmd: Command) -> io::Result<(OwnedFd, u32)> {
    if let Some(dir) = resolve_working_directory(config.cwd) {
        cmd.current_dir(dir);
    }
    let (master, slave) = open_pty()?;

    // Sane cooked mode + winsize.
    let mut t = tcgetattr(&slave)?;
    apply_sane_termios(&mut t);
    tcsetattr(&slave, OptionalActions::Now, &t)?;
    tcsetwinsize(&master, config.winsize)?;

    // Spawn `cmd` with stdio wired to the slave; `pre_exec` makes the slave
    // the controlling terminal.
    let slave_file = std::fs::File::from(slave);
    cmd.stdin(Stdio::from(slave_file.try_clone()?))
        .stdout(Stdio::from(slave_file.try_clone()?))
        .stderr(Stdio::from(slave_file))
        // Strip an inherited NO_COLOR; the shell re-exports it if intended.
        .env_remove("NO_COLOR")
        // `TERM` stays the generic `xterm-256color` for the widest shell/TUI
        // compatibility.
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        // For terminal detectors, fastfetch's `terminal` module, etc.
        .env("TERM_PROGRAM", env!("CARGO_PKG_NAME"))
        .env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    // Run the child in a UTF-8 locale: `pbcopy` with `LC_CTYPE=C` decodes
    // UTF-8 as MacRoman, so emoji arrive as mojibake.
    if let Some((key, value)) = utf8_locale_env(
        std::env::var("LC_ALL").ok().as_deref(),
        std::env::var("LC_CTYPE").ok().as_deref(),
        std::env::var("LANG").ok().as_deref(),
    ) {
        cmd.env(key, value);
    }
    // SAFETY: `pre_exec` runs in the forked child; `setsid`, signal setup, and
    // `TIOCSCTTY` are async-signal-safe, and the master is `CLOEXEC`.
    unsafe {
        cmd.pre_exec(move || {
            let _ = setsid();
            // A blocked SIGWINCH survives fork+exec, leaving nvim's handler
            // pending forever; Rust also sets SIGPIPE to SIG_IGN at startup.
            let mut empty: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut empty);
            libc::sigprocmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut());
            libc::signal(libc::SIGWINCH, libc::SIG_DFL);
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            // Make stdin (the slave) the controlling terminal, or the shell's
            // job control fails with ENOTTY.
            //
            // SAFETY: fd 0 is the slave wired to stdin.
            let _ = rustix::process::ioctl_tiocsctty(rustix::fd::BorrowedFd::borrow_raw(0));
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    let pid = child.id();
    drop(child); // Child::drop does not wait; the pid lives on in `pid`.

    // Non-blocking master for the event loop / reader thread.
    let flags = fcntl_getfl(&master)?;
    fcntl_setfl(&master, flags | OFlags::NONBLOCK)?;

    Ok((master, pid))
}

/// Spawns the user's shell over a PTY; see [`spawn`].
pub fn spawn_shell(config: &PtyConfig<'_>) -> io::Result<(OwnedFd, u32)> {
    let command = match config.command {
        Some([program, args @ ..]) => {
            let mut cmd = Command::new(program.as_str());
            cmd.args(args.iter().map(CompactString::as_str));
            cmd
        }
        _ => Command::new(shell_path()),
    };
    spawn(config, command)
}

/// Returns the child's start directory.
///
/// `cwd` if it is a live directory, else `$HOME`, else `None` to inherit. A
/// Finder/Dock launch starts at `/`; the `$HOME` fallback avoids inheriting it.
fn resolve_working_directory(cwd: Option<&Path>) -> Option<PathBuf> {
    cwd.filter(|d| d.is_dir())
        .map(Path::to_path_buf)
        .or_else(std::env::home_dir)
        .filter(|d| d.is_dir())
}

/// Returns the shell to run, `$SHELL`, else `/bin/sh`.
fn shell_path() -> PathBuf {
    std::env::var_os("SHELL").filter(|s| !s.is_empty()).unwrap_or("/bin/sh".into()).into()
}

/// Returns the locale override that forces UTF-8 character classification when
/// none of `LC_ALL`, `LC_CTYPE`, or `LANG` selects UTF-8.
///
/// Overrides `LC_ALL` only when a non-empty non-UTF-8 `LC_ALL` would shadow
/// `LC_CTYPE`; otherwise sets `LC_CTYPE` so user `LC_TIME`/`LC_MESSAGES` stay
/// intact.
fn utf8_locale_env(
    lc_all: Option<&str>,
    lc_ctype: Option<&str>,
    lang: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    let is_utf8 = |v: Option<&str>| v.is_some_and(|s| s.to_ascii_lowercase().contains("utf"));
    if is_utf8(lc_all) || is_utf8(lc_ctype) || is_utf8(lang) {
        return None;
    }
    if lc_all.is_some_and(|s| !s.is_empty()) {
        Some(("LC_ALL", "en_US.UTF-8"))
    } else {
        Some(("LC_CTYPE", "en_US.UTF-8"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cooked-output newline contract.
    ///
    /// `OPOST | ONLCR` maps the shell's bare `\n` to `\r\n`, column 0. Raw-mode
    /// TUIs clear `ONLCR` themselves.
    #[test]
    fn sane_termios_enables_cooked_output() {
        // Skip, not fail when the OS has no PTY: sandboxed CI/agents
        // without /dev/ptmx return ENXIO from `openpt`.
        let Ok(master) = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY) else {
            println!("no pseudo-terminal available; skipping");
            return;
        };
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let slave_path = ptsname(&master, Vec::new()).unwrap();
        let slave = open(&slave_path, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();

        let mut t = tcgetattr(&slave).unwrap();
        apply_sane_termios(&mut t);

        assert!(
            !t.input_modes.contains(InputModes::ISTRIP),
            "ISTRIP must stay off: it clears bit 7 of input bytes, corrupting \
             multi-byte UTF-8 (emoji paste)"
        );
        assert_utf8_input(&t);
        assert!(t.output_modes.contains(OutputModes::OPOST), "cooked output processing must be on");
        assert!(
            t.output_modes.contains(OutputModes::ONLCR),
            "bare LF must map to CRLF (column 0) for cooked-mode programs"
        );
        assert!(
            t.local_modes.contains(LocalModes::ISIG),
            "signal chars (Ctrl-C) must stay enabled"
        );
        assert!(
            t.local_modes.contains(LocalModes::ECHO),
            "the kernel must echo typed bytes (Linux bash relies on it)"
        );
        assert!(
            t.control_modes.contains(ControlModes::CREAD | ControlModes::HUPCL),
            "receiver enabled and hangup-on-close set"
        );
    }

    /// `IUTF8` keeps canonical-mode erase UTF-8 aware. `utf8_input_bit` returns
    /// the platform's bit, or `None` where it isn't available.
    fn assert_utf8_input(t: &Termios) {
        let Some(bit) = utf8_input_bit() else { return };
        assert!(
            t.input_modes.contains(bit),
            "IUTF8 must be on: canonical-mode backspace erases a whole UTF-8 \
                 code point instead of one byte"
        );
    }

    /// Drains the non-blocking master until EOF/timeout, returning its output.
    fn drain_master(mut master: std::fs::File) -> Vec<u8> {
        use std::io::Read as _;
        use std::time::{Duration, Instant};

        // The master is non-blocking, so a bare `read` returns WouldBlock while
        // the child is still starting; spin briefly and keep draining.
        let mut out = Vec::new();
        let start = Instant::now();
        let mut chunk = [0_u8; 4096];
        loop {
            match master.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if start.elapsed() >= Duration::from_secs(5) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                Err(_) => break,
            }
        }
        out
    }

    /// Spawns `/bin/sh -c pwd` in `cwd` and returns its output.
    ///
    /// `None` when no PTY is available. `-c` avoids interactive shells'
    /// blocking terminfo queries.
    fn spawn_pwd(cwd: Option<&Path>) -> Option<String> {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg("pwd");
        let config = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd,
            command: None,
        };
        let (master, child) = spawn(&config, cmd).ok()?;
        let bytes = drain_master(std::fs::File::from(master));
        // Reap the shell: `drain_master` returned at its EOF, the shell exited,
        // so this only needs one non-blocking wait to collect the zombie.
        if let Some(pid) = i32::try_from(child).ok().and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG);
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Unit test for `resolve_working_directory`, no PTY needed, so the
    /// fallback stays covered when the E2E spawn tests skip in a PTY-less
    /// sandbox.
    #[test]
    fn resolve_working_directory_keeps_a_live_directory() {
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(resolve_working_directory(Some(&cwd)).as_deref(), Some(cwd.as_path()));
    }

    #[test]
    fn resolve_working_directory_falls_back_to_home_for_missing() {
        let Some(home) = std::env::home_dir().filter(|h| h.is_dir()) else {
            println!("no usable $HOME; skipping");
            return;
        };
        let missing = std::env::temp_dir().join(format!("jetfish-missing-{}", std::process::id()));
        assert_eq!(resolve_working_directory(Some(&missing)).as_deref(), Some(home.as_path()));
    }

    #[test]
    fn resolve_working_directory_defaults_to_home() {
        let Some(home) = std::env::home_dir().filter(|h| h.is_dir()) else {
            println!("no usable $HOME; skipping");
            return;
        };
        assert_eq!(resolve_working_directory(None).as_deref(), Some(home.as_path()));
    }

    /// `OSC 7` cwd support.
    ///
    /// A child spawned with a directory starts there.
    #[test]
    fn spawn_honors_cwd() {
        let dir = std::env::temp_dir().join(format!("jetfish-cwd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let Some(text) = spawn_pwd(Some(&dir)) else {
            let _ = std::fs::remove_dir_all(&dir);
            println!("no pseudo-terminal available; skipping");
            return;
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert!(text.contains("jetfish-cwd"), "child did not start in the requested cwd: {text:?}");
    }

    /// First window, `cwd = None` starts in `$HOME`, not the parent's launch
    /// directory, which is `/` for a Finder/Dock launch.
    #[test]
    fn spawn_defaults_to_home_when_no_cwd() {
        let Some(home) = std::env::home_dir().filter(|h| h.is_dir()) else {
            println!("no usable $HOME; skipping");
            return;
        };
        let Some(text) = spawn_pwd(None) else {
            println!("no pseudo-terminal available; skipping");
            return;
        };
        assert!(
            text.contains(home.to_string_lossy().as_ref()),
            "first window did not start in $HOME: {text:?}"
        );
    }

    /// Deleted `OSC 7` directory must fall back to `$HOME`, not fail the spawn.
    #[test]
    fn spawn_falls_back_to_home_when_cwd_missing() {
        let Some(home) = std::env::home_dir().filter(|h| h.is_dir()) else {
            println!("no usable $HOME; skipping");
            return;
        };
        let missing = std::env::temp_dir().join(format!("jetfish-missing-{}", std::process::id()));
        let Some(text) = spawn_pwd(Some(&missing)) else {
            println!("no pseudo-terminal available; skipping");
            return;
        };
        assert!(
            text.contains(home.to_string_lossy().as_ref()),
            "stale cwd did not fall back to $HOME: {text:?}"
        );
    }

    /// `utf8_locale_env` override table: `LC_ALL` only when it would shadow,
    /// otherwise `LC_CTYPE`, and `None` when any var already selects UTF-8.
    #[test]
    fn utf8_locale_env_covers_inheritance_and_overrides() {
        let cases = [
            // All unset or empty: set `LC_CTYPE` only so other `LC_*` stay customizable.
            ((None, None, None), Some(("LC_CTYPE", "en_US.UTF-8"))),
            ((Some(""), Some(""), Some("")), Some(("LC_CTYPE", "en_US.UTF-8"))),
            // Any variable already naming UTF-8 keeps the inherited environment.
            ((Some("C.UTF-8"), None, None), None),
            ((None, Some("ja_JP.utf8"), None), None),
            ((None, None, Some("zh_HK.UTF-8")), None),
            // Non-empty non-UTF-8 `LC_ALL` shadows `LC_CTYPE`, so `LC_ALL` must be overridden.
            ((Some("C"), None, None), Some(("LC_ALL", "en_US.UTF-8"))),
            ((Some("POSIX"), Some("C"), Some("C")), Some(("LC_ALL", "en_US.UTF-8"))),
            // Non-UTF-8 `LANG` or `LC_CTYPE` without `LC_ALL`: override `LC_CTYPE` only.
            ((None, None, Some("zh_CN.GBK")), Some(("LC_CTYPE", "en_US.UTF-8"))),
            ((Some(""), Some("C"), Some("ja_JP.eucJP")), Some(("LC_CTYPE", "en_US.UTF-8"))),
        ];

        for ((lc_all, lc_ctype, lang), expected) in cases {
            assert_eq!(
                utf8_locale_env(lc_all, lc_ctype, lang),
                expected,
                "lc_all={lc_all:?} lc_ctype={lc_ctype:?} lang={lang:?}"
            );
        }
    }

    #[test]
    fn open_pty_sets_cloexec_on_both_ends() {
        use rustix::io::{FdFlags, fcntl_getfd};

        let (master, slave) = open_pty().expect("open_pty");
        assert!(fcntl_getfd(&master).expect("master flags").contains(FdFlags::CLOEXEC));
        assert!(fcntl_getfd(&slave).expect("slave flags").contains(FdFlags::CLOEXEC));
    }

    #[test]
    fn apply_sane_termios_clears_istrip_and_enables_utf8_input() {
        use rustix::termios::{InputModes, tcgetattr};

        let (_master, slave) = open_pty().expect("open_pty");
        let mut t = tcgetattr(&slave).expect("tcgetattr");
        // Seed dirty input bits to confirm `apply_sane_termios` clears them.
        t.input_modes.insert(InputModes::ISTRIP | InputModes::INLCR | InputModes::IGNCR);

        apply_sane_termios(&mut t);

        assert!(!t.input_modes.contains(InputModes::ISTRIP));
        assert!(!t.input_modes.contains(InputModes::INLCR));
        assert!(!t.input_modes.contains(InputModes::IGNCR));
        if let Some(utf8_bit) = utf8_input_bit() {
            assert!(t.input_modes.contains(utf8_bit));
        }
    }

    #[test]
    fn foreground_pgrp_returns_zero_on_non_tty_fd() {
        use rustix::pipe::pipe;

        let (_rx, tx) = pipe().expect("pipe");
        assert_eq!(crate::term::foreground_pgrp(&tx), 0);
    }

    #[test]
    fn foreground_pgrp_reports_live_session_group_on_spawned_pty() {
        use std::thread;
        use std::time::{Duration, Instant};

        use compact_str::CompactString;
        use rustix::termios::Winsize;

        let cmd = [
            CompactString::const_new("/bin/sh"),
            CompactString::const_new("-c"),
            CompactString::const_new("sleep 5"),
        ];
        let cfg = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd: None,
            command: Some(&cmd),
        };
        let (master, pid) = spawn_shell(&cfg).expect("spawn_shell");

        // Wait briefly for the forked child to run `setsid` + `TIOCSCTTY`.
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut pgid = 0;
        while Instant::now() < deadline {
            pgid = crate::term::foreground_pgrp(&master);
            if pgid > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(pgid > 0, "expected positive foreground pgid on Linux and BSD/macOS");

        crate::term::terminate_shell(&master, pid);
        drop(master);
    }

    #[test]
    fn terminate_shell_returns_without_blocking_when_child_ignores_sighup() {
        use std::thread;
        use std::time::{Duration, Instant};

        use compact_str::CompactString;
        use rustix::process::{Pid, WaitOptions, waitpid};
        use rustix::termios::Winsize;

        let cmd = [
            CompactString::const_new("/bin/sh"),
            CompactString::const_new("-c"),
            CompactString::const_new("trap '' HUP; sleep 10"),
        ];
        let cfg = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd: None,
            command: Some(&cmd),
        };
        let (master, pid) = spawn_shell(&cfg).expect("spawn_shell");
        // Give `/bin/sh` a moment to install `trap '' HUP`.
        thread::sleep(Duration::from_millis(30));

        let start = Instant::now();
        crate::term::terminate_shell(&master, pid);
        let elapsed = start.elapsed();
        drop(master);

        assert!(
            elapsed < Duration::from_millis(50),
            "terminate_shell stalled the caller thread for {elapsed:?}"
        );

        // Background reaper escalates after 100 ms and clears the zombie entry.
        let child = Pid::from_raw(i32::try_from(pid).expect("pid fits i32")).expect("valid pid");
        let reap_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < reap_deadline {
            match waitpid(Some(child), WaitOptions::NOHANG) {
                // `ECHILD` means the background reaper already collected the exit status.
                Ok(Some(_)) | Err(_) => return,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
            }
        }
        panic!("child {pid} was not reaped in time");
    }

    #[test]
    fn spawn_restores_default_sigpipe_in_child() {
        use std::thread;
        use std::time::{Duration, Instant};

        use compact_str::CompactString;
        use rustix::termios::Winsize;

        let wake: crate::WakeSlot = std::sync::Arc::new(std::sync::Mutex::new(None));
        // If SIGPIPE stays SIG_IGN, `yes` fails with write errors instead of
        // terminating cleanly on SIGPIPE when `head -n 1` closes the pipe.
        let cmd = [
            CompactString::const_new("/bin/sh"),
            CompactString::const_new("-c"),
            CompactString::const_new("yes | head -n 1; echo DONE"),
        ];
        let cfg = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd: None,
            command: Some(&cmd),
        };
        let (master, pid) = spawn_shell(&cfg).expect("spawn_shell");
        let (rx, exited) = crate::register(&master, wake, None).expect("register");

        let mut output = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            while let Ok(chunk) = rx.try_recv() {
                output.extend_from_slice(&chunk);
            }
            if exited.load(std::sync::atomic::Ordering::Acquire) {
                // Drain any chunk sent immediately before `mark_exit`.
                while let Ok(chunk) = rx.try_recv() {
                    output.extend_from_slice(&chunk);
                }
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let text = String::from_utf8_lossy(&output);
        assert!(text.contains("DONE"), "missing DONE marker in output: {text:?}");
        assert!(!text.contains("Broken pipe"), "SIGPIPE was left ignored in child: {text:?}");
        assert!(exited.load(std::sync::atomic::Ordering::Acquire), "expected exited flag");

        crate::term::terminate_shell(&master, pid);
        drop(master);
    }

    #[test]
    fn register_flushes_final_bytes_before_setting_exited() {
        use std::sync::atomic::Ordering;
        use std::thread;
        use std::time::{Duration, Instant};

        use compact_str::CompactString;
        use rustix::termios::Winsize;

        let wake: crate::WakeSlot = std::sync::Arc::new(std::sync::Mutex::new(None));
        let cmd = [
            CompactString::const_new("/bin/sh"),
            CompactString::const_new("-c"),
            CompactString::const_new("printf 'TAIL_OK\\n'"),
        ];
        let cfg = PtyConfig {
            winsize: Winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 },
            cwd: None,
            command: Some(&cmd),
        };
        let (master, pid) = spawn_shell(&cfg).expect("spawn_shell");
        let (rx, exited) = crate::register(&master, wake, None).expect("register");

        let deadline = Instant::now() + Duration::from_secs(2);
        while !exited.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(exited.load(Ordering::Acquire), "short command never signaled exit");

        let mut output = Vec::new();
        while let Ok(chunk) = rx.try_recv() {
            output.extend_from_slice(&chunk);
        }
        assert!(
            String::from_utf8_lossy(&output).contains("TAIL_OK"),
            "trailing bytes lost on fast exit: {:?}",
            String::from_utf8_lossy(&output)
        );

        crate::term::terminate_shell(&master, pid);
        drop(master);
    }

    /// macOS fix: `LC_CTYPE=C` makes `pbcopy` re-encode UTF-8 as `MacRoman`;
    /// `LC_ALL=en_US.UTF-8` passes bytes through. Restores the prior
    /// clipboard.
    #[test]
    #[cfg(target_os = "macos")]
    fn pbcopy_roundtrips_utf8_only_under_a_utf8_locale() {
        let saved = Command::new("pbpaste").output().ok().map(|o| o.stdout).unwrap_or_default();
        let _restore = std::mem::DropGuard::new(saved, |saved| {
            let _ = Command::new("pbcopy").stdin(Stdio::piped()).spawn().and_then(|mut c| {
                use std::io::Write;
                c.stdin.as_mut().unwrap().write_all(&saved)?;
                c.wait()
            });
        });

        // The nerd branch icon U+E0A0, 3 UTF-8 bytes.
        let input = b"\xee\x82\xa0";
        let run = |envs: &[(&str, &str)]| -> Vec<u8> {
            let mut child = Command::new("pbcopy")
                .envs(envs.iter().copied())
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            use std::io::Write;
            child.stdin.as_mut().unwrap().write_all(input).unwrap();
            child.wait().unwrap();
            Command::new("pbpaste").output().map(|o| o.stdout).unwrap_or_default()
        };

        // C locale: the documented mojibake, U+E0A0: `ÓÇ†`.
        let garbled = run(&[("LC_CTYPE", "C")]);
        assert_eq!(
            garbled,
            "\u{00d3}\u{00c7}\u{2020}".as_bytes(),
            "LC_CTYPE=C pbcopy must reproduce the MacRoman garble"
        );
        // Forced UTF-8 locale: the exact fix's environment.
        let clean = run(&[("LC_ALL", "en_US.UTF-8")]);
        assert_eq!(clean, input, "LC_ALL=en_US.UTF-8 pbcopy must round-trip the UTF-8 bytes");
    }
}
