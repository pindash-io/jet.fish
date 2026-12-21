// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Lifecycle facet.
//!
//! `PTY` polling, exit, and child state.

use glam::USizeVec2;
use jetfish_protocol::{Activity, Error};

/// A facet that polls the child and drains its queue.
///
/// Reports exit, activity and the command it last ran.
pub trait Lifecycle {
    /// Polls for new data.
    ///
    /// Returns `true` to redraw.
    fn poll(&mut self) -> Result<bool, Error> {
        Ok(false)
    }

    /// Returns `true` if the child exited.
    fn exited(&self) -> bool {
        false
    }

    /// Returns the layout generation counter.
    fn layout_generation(&self) -> u64 {
        0
    }

    /// Registers the wake callback.
    fn set_wake(&mut self, _wake: Option<jetfish_protocol::WakeCallback>) {}

    /// Returns the host-requested resize, if any.
    fn take_requested_resize(&mut self) -> Option<USizeVec2> {
        None
    }

    /// Returns the shell running or idle state.
    fn activity(&self) -> Activity {
        Activity::Unknown
    }

    /// Returns the last `OSC 133` exit code.
    fn shell_exit_code(&self) -> Option<i32> {
        None
    }

    /// Returns the current shell command line.
    fn shell_cmdline(&self) -> Option<&str> {
        None
    }
}
