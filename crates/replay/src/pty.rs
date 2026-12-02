// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Write a generated stream to a real PTY so a live terminal (or child
//! process) can read it. This is the "live" half of the debugging loop: the
//! "recorded" half is [`crate::write_log`] + [`crate::replay`].

use std::os::fd::OwnedFd;

use glam::U16Vec2;
use rustix::termios::{Winsize, tcsetwinsize};

/// Open a PTY pair, write `bytes` to the master, and return the slave fd.
pub fn write_to_pty(bytes: &[u8], grid: U16Vec2) -> std::io::Result<OwnedFd> {
    let (master, slave) = jetfish_runtime::pty::open_pty()?;

    tcsetwinsize(
        &master,
        Winsize {
            ws_row: grid.y,
            ws_col: grid.x,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;

    let mut written = 0;
    while written < bytes.len() {
        written += rustix::io::write(&master, &bytes[written..])?;
    }
    Ok(slave)
}

#[cfg(test)]
#[path = "../tests/pty/mod.rs"]
mod tests;
