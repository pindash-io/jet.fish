// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Display impl, buffer and synchronized-output mode.

use super::*;

impl Display for CellTerm {
    fn is_alt(&self) -> bool {
        self.0.state.is_alt()
    }

    fn is_main_tui(&self) -> bool {
        self.0.ext.resize.saw_sync && !self.0.state.is_alt()
    }

    fn post_tui(&self) -> bool {
        self.0.ext.resize.post_tui
    }

    fn synchronized_output_active(&self) -> bool {
        self.0.state.synchronized_output_active()
    }

    fn framed_output_active(&self) -> bool {
        self.synchronized_output_active()
            || (self.is_alt() && self.0.ext.resize.signals.implicit_frame())
    }
}
