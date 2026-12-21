// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Public rendering API.
//!
//! [`TextEngine`] marker trait over the eight facets a host drives.

mod display;
mod geometry;
mod host;
mod input;
mod lifecycle;
mod rendering;
mod selection;
mod theme;

pub use display::Display;
pub use geometry::Geometry;
pub use host::Host;
pub use input::Input;
pub use lifecycle::Lifecycle;
pub use rendering::{GlyphBatch, Rendering};
pub use selection::{CellPoint, Selection, SelectionKind, SelectionState};
pub use theme::Theme;

/// A marker over the eight facets a host drives.
///
/// [`Rendering`], [`Input`], [`Geometry`], [`Display`], [`Lifecycle`],
/// [`Theme`], [`Host`] and [`Selection`].
pub trait TextEngine:
    Rendering + Input + Geometry + Display + Lifecycle + Theme + Host + Selection
{
}

impl<T> TextEngine for T where
    T: Rendering + Input + Geometry + Display + Lifecycle + Theme + Host + Selection + ?Sized
{
}
