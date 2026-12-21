// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Vertical cursor-motion disposition, `DEC STD 070`.

/// The disposition of a vertical cursor motion, `LF` or `RI`, per `DEC STD 070`.
///
/// `Grow` is line-feed-only, where the main screen accumulates scrollback.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VerticalMotion {
    /// Grow scrollback, main screen, full-viewport region, `LF` only.
    Grow,
    /// Scroll the region up on `LF` or down on `RI`. The cursor stays
    /// at the region boundary.
    Scroll,
    /// Moves the cursor one row down on `LF` or up on `RI`, clamping
    /// at the region boundary.
    Move,
    /// The cursor sits at the boundary, outside the `DECSLRM` margins.
    ///
    /// `DEC STD 070`.
    Noop,
}

/// Returns the disposition of the line-feed controls `LF`, `IND`, `VT`, and `FF`.
///
/// `at_bottom` is the caller's region-bottom test, `inside` is
/// [`crate::inside_margins`], and `grow` is `true` on the main screen, where
/// scrollback can absorb the row.
#[must_use]
#[inline]
pub const fn line_feed(at_bottom: bool, inside: bool, grow: bool) -> VerticalMotion {
    match (at_bottom, inside, grow) {
        (false, _, _) => VerticalMotion::Move,
        (true, false, _) => VerticalMotion::Noop,
        (true, true, true) => VerticalMotion::Grow,
        (true, true, false) => VerticalMotion::Scroll,
    }
}

/// Returns the reverse-index disposition.
///
/// `at_top` is the caller's "cursor at the region top" test. `RI` never grows
/// scrollback.
#[must_use]
#[inline]
pub const fn reverse_index(at_top: bool, inside: bool) -> VerticalMotion {
    match (at_top, inside) {
        (true, true) => VerticalMotion::Scroll,
        (true, false) => VerticalMotion::Noop,
        (false, _) => VerticalMotion::Move,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_feed_disposition_is_pure() {
        // When not at the bottom, move down, grow is irrelevant.
        assert_eq!(line_feed(false, true, false), VerticalMotion::Move);
        assert_eq!(line_feed(false, false, true), VerticalMotion::Move);
        // At the bottom outside the margins, the motion is a no-op, `DEC STD 070`.
        assert_eq!(line_feed(true, false, false), VerticalMotion::Noop);
        assert_eq!(line_feed(true, false, true), VerticalMotion::Noop);
        // At the bottom inside the margins, grow on the main full region, else
        // scroll.
        assert_eq!(line_feed(true, true, true), VerticalMotion::Grow);
        assert_eq!(line_feed(true, true, false), VerticalMotion::Scroll);
    }

    #[test]
    fn reverse_index_disposition_is_pure() {
        // When not at the top, move up.
        assert_eq!(reverse_index(false, false), VerticalMotion::Move);
        // At the top outside the margins, the motion is a no-op.
        assert_eq!(reverse_index(true, false), VerticalMotion::Noop);
        // At the top inside the margins, scroll down.
        assert_eq!(reverse_index(true, true), VerticalMotion::Scroll);
    }
}
