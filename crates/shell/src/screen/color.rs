// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Palette materialization and color application.

use alloc::sync::Arc;

use jetfish_color::{Colors, Defaults, Palette};
use jetfish_command::{ColorCommand, DefaultColor};

use super::state::State;

/// Materializes a buffer's palette override from the theme default on first
/// mutation.
pub(super) fn materialize_palette<S: State>(state: &mut S, default: &Arc<Palette>) {
    let slot = state.palette();
    if slot.is_some() {
        return;
    }
    *slot = Some((**default).clone());
}

/// Applies an `OSC` color mutation to the palette and the default/highlight
/// colors.
pub(super) fn apply_color_shared(
    palette: &mut Palette,
    defaults: &mut Defaults,
    highlight: &mut Colors<Option<u32>>,
    c: ColorCommand,
) {
    match c {
        ColorCommand::SetDefault { target, rgb } => match target {
            DefaultColor::Foreground => palette.set_default_fg(Some(rgb)),
            DefaultColor::Background => palette.set_default_bg(Some(rgb)),
            DefaultColor::Cursor => defaults.cursor = rgb,
        },
        ColorCommand::ResetDefault(target) => match target {
            DefaultColor::Foreground => palette.set_default_fg(None),
            DefaultColor::Background => palette.set_default_bg(None),
            DefaultColor::Cursor => defaults.cursor = defaults.fg,
        },
        ColorCommand::SetHighlight { target, rgb } => match target {
            DefaultColor::Foreground => highlight.fg = Some(rgb),
            DefaultColor::Background => highlight.bg = Some(rgb),
            DefaultColor::Cursor => {}
        },
        ColorCommand::ResetHighlight(target) => match target {
            DefaultColor::Foreground => highlight.fg = None,
            DefaultColor::Background => highlight.bg = None,
            DefaultColor::Cursor => {}
        },
        ColorCommand::SetPalette { index, rgb } => {
            palette.set_entry(index, rgb);
        }
        ColorCommand::SetPaletteBatch(entries) => {
            for (index, rgb) in entries {
                palette.set_entry(index, rgb);
            }
        }
        ColorCommand::ResetPalette(index) => {
            let Some(i) = index else {
                palette.reset();
                return;
            };
            palette.reset_entry(i);
        }
    }
}
