// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Selection facet.
//!
//! Word and line bounds, copy-on-select, `OSC 8` links.

use alloc::string::String;

pub use jetfish_protocol::{CellPoint, SelectionKind};

/// The active text selection.  `None`, a linear anchor-active range, or a
/// column-wise, `Alt+drag` block. Making the three shapes one enum keeps the
/// invalid half-selection, `anchor` set, `active` clear, unrepresentable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SelectionState {
    /// No active selection.
    #[default]
    None,
    /// Linear selection from `anchor` to `active`.
    Linear {
        /// The selection anchor, where the drag started.
        anchor: CellPoint,
        /// The selection's live edge.
        active: CellPoint,
    },
    /// Rectangle, block selection.
    Rect {
        /// The selection anchor, where the drag started.
        anchor: CellPoint,
        /// The selection's live edge.
        active: CellPoint,
    },
}

/// A facet that resolves clicks and drags to bounds.
///
/// Copies that text and finds `OSC 8` links.
pub trait Selection {
    /// Returns the word bounds for double-click.
    fn semantic_word_bounds(&self, _col: u16, _abs_line: usize) -> Option<(u16, u16)> {
        None
    }

    /// Returns the logical-line bounds for triple-click.
    fn semantic_line_bounds(&self, abs_line: usize) -> (usize, usize) {
        (abs_line, abs_line.saturating_add(1))
    }

    /// `OSC 8` link at a point, for the click path.
    fn hyperlink_at(
        &self,
        _local_x: f32,
        _local_y: f32,
        _scroll_px: f32,
    ) -> Option<(String, Option<String>)> {
        None
    }

    /// `OSC 8` hyperlink at an absolute line and cell column.
    ///
    /// The hit test the hover underline uses. Taking the cell from the pointer
    /// once keeps hover and click on the same cell.
    fn hyperlink_cell_at(&self, _abs_line: usize, _col: usize) -> Option<(String, Option<String>)> {
        None
    }

    /// Returns the selected text.
    fn selection_text(&self, _anchor: CellPoint, _active: CellPoint) -> String {
        String::new()
    }

    /// Returns the rectangular-selection text.
    fn selection_text_rectangle(&self, anchor: CellPoint, active: CellPoint) -> String {
        self.selection_text(anchor, active)
    }

    /// Returns the last command's output.
    fn command_output_text(&self) -> Option<String> {
        None
    }

    /// Returns the last command typed.
    fn command_text(&self) -> Option<String> {
        None
    }
}
