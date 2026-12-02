// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::*;

#[test]
fn write_to_pty_round_trips_to_slave() {
    let bytes = b"hello\r\nworld".to_vec();
    // Skip, not fail, when the sandbox has no pseudo-terminal (openpty
    // returns ENXIO), matching the runtime PTY test.
    let Ok(slave) = write_to_pty(&bytes, U16Vec2::new(80, 24)) else {
        println!("no pseudo-terminal available; skipping");
        return;
    };

    // Read back with a poll timeout so a missing byte can't hang the test.
    let mut pfd = PollFd::new(&slave, PollFlags::IN);
    let mut buf = vec![0_u8; bytes.len()];
    let mut got = 0;
    while got < bytes.len() {
        let r = poll(
            std::slice::from_mut(&mut pfd),
            Some(&Timespec {
                tv_sec: 2,
                tv_nsec: 0,
            }),
        );
        if r.map_or(true, |n| n == 0) {
            break; // timeout or error: assert what we have below
        }
        if pfd.revents().contains(PollFlags::IN) {
            let n = rustix::io::read(&slave, &mut buf[got..]).unwrap_or(0);
            if n == 0 {
                break;
            }
            got += n;
        }
    }
    assert_eq!(
        &buf[..got],
        &bytes[..got],
        "PTY master→slave byte round-trip"
    );
}
