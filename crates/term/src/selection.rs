// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The active text selection.

use jetfish_engine::CellPoint;

/// The active text selection.
///
/// A `None`, a linear anchor→active range, or a column-wise (Alt+drag) block.
/// Making the three shapes one enum keeps the invalid half-selection
/// (`anchor` set, `active` clear) unrepresentable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SelectionState {
    /// No active selection.
    #[default]
    None,
    /// A linear selection from `anchor` to `active`.
    Linear {
        /// The selection anchor (where the drag started).
        anchor: CellPoint,
        /// The selection's live edge.
        active: CellPoint,
    },
    /// A rectangle (block) selection.
    Rect {
        /// The selection anchor (where the drag started).
        anchor: CellPoint,
        /// The selection's live edge.
        active: CellPoint,
    },
}
