// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Clustered line shape.
//!
//! A row is a run of [`Run`]s instead of one cell per column.

mod clustered_line;
mod materialize;
mod run;
mod run_extra;
mod write;

pub use clustered_line::ClusteredLine;
pub use run::Run;
pub use run_extra::RunExtra;

/// The sentinel for `Run::extra_idx`: no hyperlink, styles
/// or widths record.
const NO_EXTRA: u32 = u32::MAX;
