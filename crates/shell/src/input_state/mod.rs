// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Typed input-mode state.
//!
//! Kitty keyboard flags and mouse tracking.

mod kitty_keyboard;
mod mouse;

pub use kitty_keyboard::KittyKeyboard;
pub use mouse::Mouse;
