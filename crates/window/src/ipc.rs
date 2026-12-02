// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Single-instance IPC over a Unix domain socket.
//!
//! With `--single-instance`, the first `jetfish` process binds a per-user socket;
//! later invocations send a `new-window` request with their CLI args and exit,
//! and the running instance opens a window instead of spawning again.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use compact_str::CompactString;
use smallvec::SmallVec;

/// The `new-window` request header sent by later invocations.
const NEW_WINDOW: &[u8] = b"new-window";

/// The data forwarded to a running instance when a later invocation asks it
/// to open a new window (e.g. `jetfish --single-instance -e htop` while an
/// instance runs, or the desktop `new-window` action).
#[derive(Debug, Clone, Default)]
pub struct NewWindowRequest {
    /// Command to run in the new window (program + args).
    pub command: Option<SmallVec<CompactString, 4>>,
    /// Initial window title.
    pub title: Option<CompactString>,
    /// Initial window class/app-id.
    pub class: Option<CompactString>,
    /// Initial working directory.
    pub cwd: Option<PathBuf>,
    /// Startup-notification token (populated on the receiving side).
    pub activation_token: Option<CompactString>,
}

/// The single-instance channel resolved at startup.
#[derive(Debug)]
pub struct Ipc {
    listener: Option<UnixListener>,
}

impl Ipc {
    /// A disabled channel.
    ///
    /// Single-instance is off, so nothing is forwarded and nothing is served.
    pub fn disabled() -> Self {
        Self { listener: None }
    }

    /// Resolve single-instance for `request`.
    ///
    /// Returns `None` when the request was forwarded to a running instance.
    ///
    /// The caller should exit without building an app.
    pub fn acquire(request: &NewWindowRequest) -> Option<Self> {
        let Some(path) = socket_path() else {
            return Some(Self { listener: None });
        };
        match acquire_socket(&path) {
            SocketState::Server(listener) => Some(Self {
                listener: Some(listener),
            }),
            SocketState::Taken => {
                let _ = send(&path, request);
                None
            }
        }
    }

    /// Serve forwarded requests on a background thread, invoking
    /// `on_new_window` for each decoded request. A no-op when single-instance
    /// is unavailable.
    pub fn serve(self, on_new_window: impl FnMut(NewWindowRequest) + Send + 'static) {
        let Some(listener) = self.listener else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("instance".into())
            .spawn(move || serve_loop(listener, on_new_window));
    }
}

/// The raw socket-acquire outcome.
enum SocketState {
    Server(UnixListener),
    Taken,
}

/// Encode a [`NewWindowRequest`] as a nul-delimited payload after the
/// `new-window` header. `argv` can't contain nul, so nul is unambiguous.
///
/// The startup-notification token is read from the forwarding invocation's
/// env here, so the sender needs no plumbing.
fn encode_request(req: &NewWindowRequest) -> Vec<u8> {
    let token = std::env::var("XDG_ACTIVATION_TOKEN")
        .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
        .ok()
        .unwrap_or_default();
    let mut msg = NEW_WINDOW.to_vec();
    for field in [
        req.title.as_deref().unwrap_or(""),
        req.class.as_deref().unwrap_or(""),
        req.cwd
            .as_ref()
            .map(|p| p.to_string_lossy())
            .as_deref()
            .unwrap_or(""),
        token.as_str(),
    ] {
        msg.push(0);
        msg.extend_from_slice(field.as_bytes());
    }
    if let Some(cmd) = &req.command {
        for arg in cmd {
            msg.push(0);
            msg.extend_from_slice(arg.as_str().as_bytes());
        }
    }
    msg
}

/// Decode a payload produced by [`encode_request`]. A bare `new-window`
/// message decodes to a default (no-op) request.
fn decode_request(bytes: &[u8]) -> Option<NewWindowRequest> {
    let mut fields = bytes.split(|&b| b == 0);
    if fields.next()? != NEW_WINDOW {
        return None;
    }
    let compact = CompactString::from_utf8_lossy;
    let mut opt =
        || -> Option<CompactString> { fields.next().map(compact).filter(|s| !s.is_empty()) };
    let title = opt();
    let class = opt();
    let cwd = opt().map(|s| PathBuf::from(s.as_str()));
    let activation_token = opt();
    let command: SmallVec<CompactString, 4> = fields.map(compact).collect();
    let command = (!command.is_empty()).then_some(command);
    Some(NewWindowRequest {
        command,
        title,
        class,
        cwd,
        activation_token,
    })
}

/// The active Hyprland workspace id, if Hyprland is reachable. The socket is
/// keyed by workspace so a forwarded `new-window` opens on the workspace it
/// was launched from: Hyprland ties new surfaces created by an existing
/// process to that process's workspace, not the active one.
fn active_workspace() -> Option<u32> {
    let out = std::process::Command::new("hyprctl")
        .args(["activeworkspace", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json = std::str::from_utf8(&out.stdout).ok()?;
    json.split("\"id\":")
        .nth(1)?
        .split(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

/// The per-workspace socket path.
///
/// `$XDG_RUNTIME_DIR/jetfish-{ws}.sock` on Hyprland (falling back to the
/// unkeyed `jetfish.sock` elsewhere), or `~/.local/state/jetfish/...` when
/// `XDG_RUNTIME_DIR` is absent.
fn socket_path() -> Option<PathBuf> {
    let dir = if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(dir)
    } else {
        let home = std::env::home_dir()?;
        let dir = home.join(".local/state/jetfish");
        std::fs::create_dir_all(&dir).ok()?;
        dir
    };
    let name = match active_workspace() {
        Some(ws) => format!("jetfish-{ws}.sock"),
        None => "jetfish.sock".to_owned(),
    };
    Some(dir.join(name))
}

/// Try to become the single-instance server. A stale socket left by a crashed
/// instance is removed before rebinding.
fn acquire_socket(path: &Path) -> SocketState {
    // A connectable socket means a live instance already owns it.
    if UnixStream::connect(path).is_ok() {
        return SocketState::Taken;
    }
    // Stale (or absent): clear and rebind. A lost race with another process
    // reads as `Taken`.
    let _ = std::fs::remove_file(path);
    match UnixListener::bind(path) {
        Ok(listener) => SocketState::Server(listener),
        Err(_) => SocketState::Taken,
    }
}

/// Connect to a running instance and write `request` as a length-prefixed
/// frame. Returns `true` when the message was delivered.
fn send(path: &Path, request: &NewWindowRequest) -> bool {
    let Ok(mut stream) = UnixStream::connect(path) else {
        return false;
    };
    let payload = encode_request(request);
    let Ok(len) = u32::try_from(payload.len()) else {
        return false;
    };
    stream.write_all(&len.to_le_bytes()).is_ok() && stream.write_all(&payload).is_ok()
}

/// Reads one length-prefixed frame from `stream`.
fn read_frame(stream: &mut UnixStream) -> std::io::Result<Vec<u8>> {
    let mut len = [0_u8; 4];
    stream.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    let mut buf = vec![0; len];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

/// Serve `listener` for the process lifetime, invoking `on_new_window` for
/// each decoded `new-window` request.
fn serve_loop(listener: UnixListener, mut on_new_window: impl FnMut(NewWindowRequest)) {
    for mut stream in listener.incoming().flatten() {
        // Length-prefixed framing never waits for eof, so a probe or a
        // lingering connection can't stall the accept loop.
        let Ok(buf) = read_frame(&mut stream) else {
            continue;
        };
        if let Some(request) = decode_request(&buf) {
            on_new_window(request);
        }
    }
}
