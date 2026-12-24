// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Command-line argument parsing.

use clap::Parser;
use compact_str::CompactString;

/// The Jetfish CLI: a GPU-accelerated terminal emulator.
#[derive(Debug, Parser)]
#[command(name = "jetfish", version, about, disable_help_subcommand = true)]
pub struct Cli {
    /// Command to run instead of the shell; consumes the rest of the line.
    ///
    /// Applies to the first engine only; a forwarded window's command wins.
    #[arg(
        short = 'e',
        long = "exec",
        value_name = "CMD",
        num_args = 0..,
        allow_hyphen_values = true
    )]
    pub command: Option<Vec<CompactString>>,

    /// Initial window title.
    #[arg(long, value_name = "TITLE")]
    pub title: Option<CompactString>,

    /// Initial window class/app-id.
    #[arg(long, value_name = "CLASS")]
    pub class: Option<CompactString>,

    /// Initial working directory.
    ///
    /// Applies to the first engine only; a forwarded window's cwd wins.
    #[arg(long = "working-directory", value_name = "DIR")]
    pub cwd: Option<std::path::PathBuf>,

    /// Reuse a running instance: forward the request to it and exit, before
    /// loading config, fonts, or the GPU.
    #[arg(long)]
    pub single_instance: bool,
}
