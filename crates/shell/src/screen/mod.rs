// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Dual-buffer shell.
//!
//! `Screen<S, T>` holds a main and an alternate buffer and derefs to the
//! active one.

mod color;
mod dual;
mod input;
mod state;

pub use dual::Screen;
pub use input::TermInput;
pub use state::State;
