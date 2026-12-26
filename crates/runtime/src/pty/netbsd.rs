// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! NetBSD-specific PTY helpers.

use core::ffi::{c_char, c_int};

use rustix::fd::{AsFd, AsRawFd};
use rustix::ffi::{CStr, CString};
use rustix::io::Errno;

/// Resolves the PTY slave path via `ptsname_r`.
pub(super) fn ptsname<Fd: AsFd, B: Into<Vec<u8>>>(fd: Fd, reuse: B) -> rustix::io::Result<CString> {
    unsafe extern "C" {
        fn ptsname_r(masterfd: c_int, buf: *mut c_char, buflen: usize) -> c_int;
    }

    let mut buf = reuse.into();
    buf.clear();
    buf.resize(128, 0);

    loop {
        let rc = unsafe {
            ptsname_r(fd.as_fd().as_raw_fd(), buf.as_mut_ptr().cast::<c_char>(), buf.len())
        };
        if rc == 0 {
            let len = CStr::from_bytes_until_nul(&buf).map_err(|_| Errno::INVAL)?.to_bytes().len();
            buf.truncate(len);
            return CString::new(buf).map_err(|_| Errno::INVAL);
        }
        let raw_err = if rc == -1 {
            std::io::Error::last_os_error().raw_os_error().unwrap_or(rc)
        } else {
            rc
        };
        let err = Errno::from_raw_os_error(raw_err);
        if err != Errno::RANGE {
            return Err(err);
        }
        buf.resize(buf.len() * 2, 0);
    }
}
