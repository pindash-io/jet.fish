// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `SGR` text attributes and color resolution.
//!
//! Provides pen and span styles, `DECCARA` rectangle flags, and `SGR` color
//! resolution.
//!
//! # Examples
//!
//! [`Attrs`] is a packed pen. Each `with_*` builder returns a new pen:
//!
//! ```
//! use jetfish_style::Attrs;
//!
//! let attrs = Attrs::DEFAULT.with_bold(true).with_italic(true);
//! assert!(attrs.bold());
//! assert!(attrs.italic());
//! assert!(!attrs.inverse());
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![no_std]
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(target_pointer_width = "64", warn(clippy::trivially_copy_pass_by_ref))]
#![warn(rustdoc::unescaped_backticks)]
mod attrs;
mod deccara;
mod resolve;
mod style;

pub use attrs::Attrs;
pub use deccara::{apply_rect_flags, rect_attr_mask};
pub use resolve::{apply_sgr_effects, bold_to_bright, resolve_colors, reverse_colors};
pub use style::Style;
