// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Single-instance IPC over a Unix domain socket.
//!
//! With `--single-instance`, the first process binds a per-user socket. Later
//! invocations send a `new-window` request with their CLI args and exit.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use compact_str::CompactString;
use smallvec::SmallVec;

use crate::platform::activation_token;

/// The `new-window` request header sent by later invocations.
const NEW_WINDOW: &[u8] = b"new-window";

/// The data forwarded to a running instance when a later invocation asks it to
/// open a new window.
#[derive(Debug, Clone, Default)]
pub struct NewWindowRequest {
    /// The command to run in the new window, program + args.
    pub command: Option<SmallVec<CompactString, 4>>,
    /// The initial window title.
    pub title: Option<CompactString>,
    /// The initial window class/app-id.
    pub class: Option<CompactString>,
    /// The initial working directory.
    pub cwd: Option<PathBuf>,
    /// The startup-notification token, populated on the receiving side.
    pub activation_token: Option<CompactString>,
}

/// The single-instance channel resolved at startup.
#[derive(Debug)]
pub struct Ipc {
    listener: Option<UnixListener>,
}

impl Ipc {
    /// Returns a disabled channel.
    #[must_use]
    pub const fn disabled() -> Self {
        Self { listener: None }
    }

    /// Resolves single-instance for `request`.
    ///
    /// Returns `None` when forwarded to a running instance; the caller should
    /// exit.
    #[must_use]
    pub fn acquire(app: &str, request: &NewWindowRequest) -> Option<Self> {
        let Some(path) = socket_path(app) else {
            return Some(Self { listener: None });
        };
        match acquire_socket(&path) {
            SocketState::Server(listener) => Some(Self { listener: Some(listener) }),
            SocketState::Taken => {
                let _ = send(&path, request);
                None
            }
        }
    }

    /// Serves forwarded requests on a background thread, invoking
    /// `on_new_window` for each decoded request. A no-op when
    /// single-instance is unavailable.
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

/// Encodes a [`NewWindowRequest`] as a nul-delimited payload after
/// the `new-window` header: `argv` cannot contain nul.
fn encode_request(req: &NewWindowRequest) -> Vec<u8> {
    let token = activation_token().unwrap_or_default();
    let mut msg = NEW_WINDOW.to_vec();
    for field in [
        req.title.as_deref().unwrap_or_default(),
        req.class.as_deref().unwrap_or_default(),
        req.cwd.as_ref().map(|p| p.to_string_lossy()).as_deref().unwrap_or_default(),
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

/// Decodes a payload produced by [`encode_request`]. A bare `new-window`
/// message decodes to a default, no-op request.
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
    Some(NewWindowRequest { command, title, class, cwd, activation_token })
}

/// Returns the active Hyprland workspace id, if reachable.
fn active_workspace() -> Option<u32> {
    let out =
        std::process::Command::new("hyprctl").args(["activeworkspace", "-j"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let json = std::str::from_utf8(&out.stdout).ok()?;
    json.split("\"id\":").nth(1)?.split(',').next()?.trim().parse().ok()
}

/// Returns the per-workspace socket path, `$XDG_RUNTIME_DIR/{app}-{ws}.sock`,
/// the unkeyed `{app}.sock` elsewhere, or under `~/.local/state` if unset.
fn socket_path(app: &str) -> Option<PathBuf> {
    let dir = if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(dir)
    } else {
        let home = std::env::home_dir()?;
        let dir = home.join(".local/state").join(app);
        std::fs::create_dir_all(&dir).ok()?;
        dir
    };
    let name = match active_workspace() {
        Some(ws) => format!("{app}-{ws}.sock"),
        None => format!("{app}.sock"),
    };
    Some(dir.join(name))
}

/// Tries to become the single-instance server, removing a stale socket left
/// by a crashed instance.
fn acquire_socket(path: &Path) -> SocketState {
    // A connectable socket means a live instance already owns it.
    if UnixStream::connect(path).is_ok() {
        return SocketState::Taken;
    }
    // Stale, or absent: clear and rebind. A lost race with another process
    // reads as `Taken`.
    let _ = std::fs::remove_file(path);
    match UnixListener::bind(path) {
        Ok(listener) => SocketState::Server(listener),
        Err(_) => SocketState::Taken,
    }
}

/// Connects to a running instance and writes `request` as a length-prefixed
/// frame.
///
/// Returns `true` when the message was delivered.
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

/// Serves `listener` for the process lifetime, invoking `on_new_window` for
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
