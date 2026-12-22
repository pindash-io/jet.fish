// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Host impl, the queued `OSC` events the window consumes.

use super::*;

impl Host for CellTerm {
    fn take_title(&mut self) -> Option<CompactString> {
        self.0.state.take_title()
    }

    fn title(&self) -> Option<CompactString> {
        self.0.state.title().map(Into::into)
    }

    fn cwd(&self) -> Option<std::path::PathBuf> {
        jetfish_command::cwd_path(self.0.state.cwd()?)
    }

    fn take_clipboard(&mut self) -> Option<Vec<u8>> {
        self.0.state.take_clipboard()
    }

    fn take_notification(&mut self) -> Option<CompactString> {
        self.0.state.take_notification()
    }

    fn take_mouse_cursor(&mut self) -> Option<CompactString> {
        self.0.state.take_mouse_cursor()
    }

    fn take_bell(&mut self) -> bool {
        self.0.state.take_bell()
    }
}
