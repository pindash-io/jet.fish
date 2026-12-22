// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Small runtime helpers, paste encoding, engine ids.

/// Builds the PTY paste bytes, bracketed pastes wrap in `ESC[200~...201~`,
/// unbracketed ones normalize `\r\n` and `\n` to `\r`, and unsafe control
/// bytes become spaces.
#[must_use]
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + if bracketed { 12 } else { 0 });
    if bracketed {
        out.extend_from_slice(b"\x1b[200~");
    }
    let mut prev_cr = false;
    for b in text.bytes() {
        let is_cr = b == b'\r';
        match b {
            // Unsafe control bytes: space.
            0x00 | 0x03 | 0x04 | 0x05 | 0x08 | 0x0f | 0x11 | 0x12 | 0x13 | 0x15 | 0x16 | 0x17
            | 0x1a | 0x1b | 0x1c | 0x7f => out.push(b' '),
            // Collapse CRLF into one submit in unbracketed mode.
            b'\n' if !bracketed => {
                if !prev_cr {
                    out.push(b'\r');
                }
            }
            b => out.push(b),
        }
        prev_cr = is_cr;
    }
    if bracketed {
        out.extend_from_slice(b"\x1b[201~");
    }
    out
}

/// Writes `data` to `fd`, retrying partial writes and yielding on a
/// full, non-blocking pipe.
pub fn write_fd_all(fd: std::os::fd::BorrowedFd<'_>, mut data: &[u8]) {
    while !data.is_empty() {
        match rustix::io::write(fd, data) {
            Ok(0) => break,
            Ok(n) => data = &data[n..],
            Err(rustix::io::Errno::INTR) => continue,
            Err(rustix::io::Errno::AGAIN) => {
                std::thread::yield_now();
                continue;
            }
            Err(_) => break,
        }
    }
}

/// Returns the next sequential terminal-engine id, `1, 2, 3, ...`.
pub(crate) fn next_engine_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsFd;
    use std::thread;
    use std::time::Duration;

    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use rustix::io::{Errno, read, write};
    use rustix::pipe::pipe;

    use super::{paste_bytes, write_fd_all};

    fn set_nonblocking(fd: impl AsFd) {
        let flags = fcntl_getfl(&fd).expect("fcntl_getfl");
        fcntl_setfl(&fd, flags | OFlags::NONBLOCK).expect("fcntl_setfl");
    }

    #[test]
    fn write_fd_all_handles_empty_input() {
        let (_rx, tx) = pipe().expect("pipe");
        set_nonblocking(&tx);
        write_fd_all(tx.as_fd(), b"");
    }

    #[test]
    fn write_fd_all_retries_past_eagain_and_preserves_order() {
        let (rx, tx) = pipe().expect("pipe");
        set_nonblocking(&tx);

        // Fill the kernel pipe buffer until the next write returns `EAGAIN`.
        let filler = [b'x'; 4096];
        let mut prefilled = 0_usize;
        loop {
            match write(&tx, &filler) {
                Ok(n) => prefilled += n,
                Err(Errno::AGAIN) => break,
                Err(e) => panic!("unexpected error while filling pipe: {e:?}"),
            }
        }
        assert!(prefilled > 0);

        // Payload larger than a typical 64 KiB pipe buffer forces partial writes + EAGAIN.
        let payload: Vec<u8> = (0..128 * 1024).map(|i| (i % 251) as u8).collect();
        let expected_total = prefilled + payload.len();

        let reader = thread::spawn(move || {
            // Delay briefly so `write_fd_all` definitely hits `Errno::AGAIN` first.
            thread::sleep(Duration::from_millis(10));
            let mut received = Vec::with_capacity(expected_total);
            let mut chunk = [0_u8; 8192];
            loop {
                match read(&rx, &mut chunk) {
                    Ok(0) => break,
                    Ok(n) => received.extend_from_slice(&chunk[..n]),
                    Err(Errno::INTR) => continue,
                    Err(e) => panic!("unexpected read error: {e:?}"),
                }
            }
            received
        });

        write_fd_all(tx.as_fd(), &payload);
        // Drop write end so the reader observes EOF after draining all bytes.
        drop(tx);

        let received = reader.join().expect("reader thread");
        assert_eq!(received.len(), expected_total);
        assert!(received[..prefilled].iter().all(|&b| b == b'x'));
        assert_eq!(&received[prefilled..], payload.as_slice());
    }

    #[test]
    fn write_fd_all_stops_cleanly_on_broken_pipe() {
        let (rx, tx) = pipe().expect("pipe");
        set_nonblocking(&tx);
        drop(rx);

        // Must exit via `Err(Errno::PIPE)` instead of looping forever.
        write_fd_all(tx.as_fd(), b"hello after reader closed");
    }

    #[test]
    fn paste_bytes_wraps_bracketed_and_preserves_newlines() {
        let input = "ls -la\r\npwd\n";
        let out = paste_bytes(input, true);
        assert_eq!(out, b"\x1b[200~ls -la\r\npwd\n\x1b[201~");
    }

    #[test]
    fn paste_bytes_collapses_crlf_and_maps_lf_to_cr_when_unbracketed() {
        assert_eq!(paste_bytes("a\r\nb\nc\rd", false), b"a\rb\rc\rd");
        // Two consecutive blank CRLF lines must stay two submits, not four.
        assert_eq!(paste_bytes("\r\n\r\n", false), b"\r\r");
    }

    #[test]
    fn paste_bytes_sanitizes_unsafe_controls_in_both_modes() {
        let raw = "\x00\x03\x04\x08\x1b[31mhi\x1c\x7f";
        let unbracketed = paste_bytes(raw, false);
        assert_eq!(unbracketed, b"     [31mhi  ");

        let bracketed = paste_bytes(raw, true);
        assert_eq!(bracketed, b"\x1b[200~     [31mhi  \x1b[201~");
    }

    #[test]
    fn paste_bytes_keeps_utf8_and_tabs_intact() {
        let input = "\t你好 🐟";
        assert_eq!(paste_bytes(input, false), input.as_bytes());
        assert_eq!(
            paste_bytes(input, true),
            [b"\x1b[200~".as_slice(), input.as_bytes(), b"\x1b[201~".as_slice()].concat()
        );
    }
}
