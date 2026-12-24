// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The terminal identity reported in query replies.

/// The terminal name, version, and OS name for `XTVERSION` and `XTGETTCAP`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TerminalInfo {
    /// The terminal name, the `XTGETTCAP` `tn` capability and `XTVERSION`.
    pub name: &'static str,
    /// The terminal version, the `XTVERSION` reply.
    pub version: &'static str,
    /// The OS name, the `termcap` reply.
    pub os: &'static str,
}

impl TerminalInfo {
    /// Creates a terminal identity from its parts.
    #[must_use]
    pub const fn new(name: &'static str, version: &'static str, os: &'static str) -> Self {
        Self { name, version, os }
    }
}
