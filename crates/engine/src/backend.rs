// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Runtime-pluggable screen backend.

use alloc::boxed::Box;
use std::path::Path;

use compact_str::CompactString;
use jetfish_protocol::Result;

use crate::engine::TextEngine;

/// A concrete terminal engine, driven with protocol key events.
pub type Engine = Box<dyn TextEngine + 'static>;

/// The spawn configuration a backend needs to spawn a shell for a new surface.
#[derive(Clone, Debug)]
pub struct SpawnConfig<'a> {
    /// The working directory for the child shell.
    pub cwd: Option<&'a Path>,
    /// The command, program + args to run instead of the shell.
    pub command: Option<&'a [CompactString]>,
}

impl<'a> SpawnConfig<'a> {
    /// Creates a spawn config from its parts.
    #[must_use]
    pub const fn new(cwd: Option<&'a Path>, command: Option<&'a [CompactString]>) -> Self {
        Self { cwd, command }
    }
}

/// A runtime-pluggable screen backend factory.
///
/// Builds an engine from the shared spawn config.
pub trait ScreenBackend: Sync {
    /// Spawns an engine for the surface.
    fn spawn(&self, config: &SpawnConfig<'_>) -> Result<Engine>;
}
