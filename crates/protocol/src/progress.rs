// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC 9;4` progress-bar state.

/// `OSC 9;4` progress-bar state, as used by modern terminal emulators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Progress {
    /// No progress bar is shown.
    #[default]
    Hidden,
    /// `OSC 9;4;0` begins an indeterminate bar. The terminal animates it.
    Indeterminate,
    /// `OSC 9;4;1;<n>` is determinate progress, percent `0..=100`.
    Percent(u8),
    /// `OSC 9;4;2` completes.
    Done,
    /// `OSC 9;4;3` errors.
    Error,
}
