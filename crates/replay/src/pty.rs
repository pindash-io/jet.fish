// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Writes a generated stream to a real PTY.

use std::io::Write as _;
use std::os::fd::OwnedFd;

use glam::U16Vec2;
use rustix::termios::{Winsize, tcsetwinsize};

/// Opens a PTY pair, writes `bytes` to the master, and returns the slave fd.
pub fn write_to_pty(bytes: &[u8], grid: U16Vec2) -> std::io::Result<OwnedFd> {
    let (master, slave) = jetfish_runtime::pty::open_pty()?;

    tcsetwinsize(&master, Winsize { ws_row: grid.y, ws_col: grid.x, ws_xpixel: 0, ws_ypixel: 0 })?;

    std::fs::File::from(master).write_all(bytes)?;
    Ok(slave)
}
