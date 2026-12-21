// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor geometry.

use vtty::CursorStyle;

/// The default cursor style, vertical bar.
pub const STYLE: CursorStyle = CursorStyle::Bar;

/// The width of the vertical bar cursor in pixels.
pub const BAR_WIDTH: u16 = 2;

/// The border width of the hollow, blurred cursor outline in pixels.
pub const HOLLOW_BORDER_WIDTH: u16 = 1;

/// The height of the underline cursor in pixels.
pub const UNDERLINE_HEIGHT: u16 = 2;
