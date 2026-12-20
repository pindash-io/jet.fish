// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Grid's size, region, margin, and position type aliases.

use glam::USizeVec2;

/// The terminal grid size in cells.
///
/// `.x` = columns, `.y` = rows.
pub type Grid = USizeVec2;

/// The DECSTBM scroll region.
///
/// `.x` = top, `.y` = bottom (inclusive; 0-based).
pub type ScrollRegion = USizeVec2;

/// The DECSLRM horizontal margins.
///
/// `.x` = left, `.y` = right (0-based inclusive).
pub type Margins = USizeVec2;

/// A 2D cell position.
///
/// `.x` = 0-based column, `.y` = 0-based row/line index.
pub type CursorPos = USizeVec2;
