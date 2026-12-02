// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A physical cell coordinate for selection and hit-testing.

/// A physical cell coordinate for selection/hit-testing.
///
/// `(col, line)`, 0-based. `line` is an absolute scrollback index (may exceed
/// the viewport).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CellPoint {
    /// The 0-based cell column.
    pub col: u16,
    /// The 0-based absolute line.
    pub line: usize,
}
