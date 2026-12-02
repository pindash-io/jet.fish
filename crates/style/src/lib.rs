// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! SGR text attributes.
//!
//! The pen, span styles, and DECCARA rectangle flags.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![no_std]

mod attrs;
mod deccara;

pub use attrs::{Attrs, Style, apply_sgr_effects, bold_to_bright, reverse_colors};
pub use deccara::{apply_rect_flags, rect_attr_mask};
