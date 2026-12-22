// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Screen-level intern table for cell `SGR` attributes.

use jetfish_protocol::{Entry, FixedState, HashMap};
use jetfish_style::Attrs;
use smallvec::SmallVec;

/// The inline capacity.
const STYLE_INTERN_INLINE: usize = 64;

/// The distinct-style count where the linear scan gives way to the hash map.
const STYLE_INTERN_MAP_AT: usize = 16;

/// The intern table for cell `SGR` attributes.
///
/// Cells store a `u16` `style_id`; `0` is always [`Attrs::DEFAULT`].
#[derive(Debug)]
pub struct StyleSet {
    /// The inline storage.
    styles: SmallVec<Attrs, { STYLE_INTERN_INLINE }>,
    /// The `Attrs`-to-`style_id` map, built once the table reaches
    /// [`STYLE_INTERN_MAP_AT`].
    map: Option<HashMap<Attrs, u16>>,
    /// The most recently interned style.
    last: (Attrs, u16),
}

impl StyleSet {
    /// Returns a fresh table with the blank style at id 0.
    #[must_use]
    pub const fn new() -> Self {
        Self { styles: SmallVec::inline([Attrs::DEFAULT]), map: None, last: (Attrs::DEFAULT, 0) }
    }

    /// Interns `attrs`, returning its 0-based id. A full table, a fuzzer-only
    /// state, returns the blank id 0 when the id would exceed `u16::MAX`.
    #[must_use]
    #[inline]
    pub fn intern(&mut self, attrs: Attrs) -> u16 {
        if attrs == Attrs::DEFAULT {
            return 0;
        }
        // Fast path: a run under one pen repeats the previous cell's style.
        if self.last.0 == attrs {
            return self.last.1;
        }
        let Self { styles, map, last } = self;
        let id = match map {
            // `entry` probes once for the lookup-or-insert; `get` plus
            // `insert` would hash the same key twice.
            Some(map) => match map.entry(attrs) {
                Entry::Occupied(e) => *e.get(),
                Entry::Vacant(e) => {
                    let Ok(id) = u16::try_from(styles.len()) else { return 0 };
                    styles.push(attrs);
                    e.insert(id);
                    id
                }
            },
            // Linear scan, allocation-free below the map threshold.
            None if let Some(i) = styles.iter().copied().position(|a| a == attrs) => i as u16,
            None => {
                let Ok(id) = u16::try_from(styles.len()) else { return 0 };
                styles.push(attrs);
                if styles.len() >= STYLE_INTERN_MAP_AT {
                    map.replace(Self::build_map(styles));
                }
                id
            }
        };
        *last = (attrs, id);
        id
    }

    /// Resolves a style id back to its [`Attrs`].
    #[must_use]
    #[inline]
    pub fn attrs(&self, id: u16) -> Attrs {
        self.styles.get(id as usize).copied().unwrap_or(Attrs::DEFAULT)
    }

    /// Returns the number of interned styles, including the blank id 0.
    #[must_use]
    #[inline]
    pub const fn len(&self) -> usize {
        self.styles.len()
    }

    /// Returns `true` if the style table is empty, no interned styles.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    /// Drops every style except the blank id 0.
    pub fn reset(&mut self) {
        self.styles.truncate(1);
        self.map = None;
        self.last = (Attrs::DEFAULT, 0);
    }

    /// Replaces the table wholesale, mark-and-sweep compaction.
    pub fn rebuild(&mut self, styles: &[Attrs]) {
        if styles.is_empty() {
            self.reset();
            return;
        }
        self.map = (styles.len() >= STYLE_INTERN_MAP_AT).then(|| Self::build_map(styles));
        self.styles.clear();
        self.styles.extend_from_slice_copy(styles);
        self.last = (Attrs::DEFAULT, 0);
    }

    /// Builds the `Attrs`-to-`style_id` map from the table.
    fn build_map(styles: &[Attrs]) -> HashMap<Attrs, u16> {
        let mut map = HashMap::with_capacity_and_hasher(styles.len(), FixedState::default());
        map.extend(styles.iter().copied().zip(0..=u16::MAX));
        map
    }
}

impl Default for StyleSet {
    /// Returns the canonical empty table, the blank style at id 0.
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl core::ops::Deref for StyleSet {
    type Target = [Attrs];

    #[inline]
    fn deref(&self) -> &[Attrs] {
        self.styles.as_ref()
    }
}
