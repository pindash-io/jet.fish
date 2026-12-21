// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Theme facet.
//!
//! Color scheme, palette, and default colors.

use crate::Rgba;

/// A facet that applies and reports the color theme.
pub trait Theme {
    /// Reports the detected color scheme.
    fn set_color_scheme(&mut self, _scheme: u8) {}

    /// Applies a theme, the baked palette + defaults + selection highlight.
    fn set_theme(&mut self, _theme: &jetfish_color::Theme) {}

    /// Returns the current default background color.
    ///
    /// The viewport clear color, as `[r,g,b,a]`.
    fn default_bg(&self) -> Rgba {
        [0.0, 0.0, 0.0, 1.0]
    }

    /// Returns the current default foreground, text color, as `[r, g, b, a]`.
    fn default_fg(&self) -> Rgba {
        [1.0, 1.0, 1.0, 1.0]
    }

    /// Regenerates the 256-color palette.
    fn regenerate_palette(&mut self, _harmonious: bool) {}

    /// Returns the selection highlight color.
    fn highlight_bg(&self) -> Option<Rgba> {
        None
    }
}
