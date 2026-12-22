// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Default terminal flags.

use vtty::TermFlags;

/// The cell screen's power-on modes: cursor visible, autowrap, cursor blink.
pub const DEFAULT_FLAGS: TermFlags =
    TermFlags::CURSOR_VISIBLE.union(TermFlags::WRAPAROUND).union(TermFlags::CURSOR_BLINK);
