// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Screen-level intern table for cell SGR attributes.

use smallvec::SmallVec;

use jetfish_protocol::{FixedState, HashMap};
use jetfish_style::Attrs;

/// Inline capacity: a theme-sized session (16 Base16 colors × fg/bg/attr
/// combos) never reaches the heap.
const STYLE_INTERN_INLINE: usize = 64;

/// Distinct-style count where the linear scan gives way to the hash map,
/// below the inline capacity so a spilled table is always hash-accelerated.
const STYLE_INTERN_MAP_AT: usize = 16;

/// Screen-level intern table for cell SGR attributes; cells store a `style_id`
/// (a `u16`); `0` is always [`Attrs::DEFAULT`].
#[derive(Debug)]
pub struct StyleSet {
    /// Inline storage: a handful of SGR styles stays off the heap.
    styles: SmallVec<Attrs, { STYLE_INTERN_INLINE }>,
    /// `Attrs → style_id`, built once the table reaches
    /// [`STYLE_INTERN_MAP_AT`].
    map: Option<HashMap<Attrs, u16>>,
    /// The most recently interned style.
    ///
    /// A streaming run of text under one SGR pen repeats it, so this
    /// short-circuits the table scan/hash.
    last: (Attrs, u16),
}

impl StyleSet {
    /// A fresh table with the blank style at id 0.
    #[must_use]
    pub fn new() -> Self {
        let mut styles = SmallVec::new();
        styles.push(Attrs::DEFAULT);
        Self {
            styles,
            map: None,
            last: (Attrs::DEFAULT, 0),
        }
    }

    /// Intern `attrs`, returning its 0-based id. When the table is full (a
    /// fuzzer-only state: 65535 distinct styles), degrade to the blank id 0
    /// instead of overflowing.
    #[inline]
    #[must_use]
    pub fn intern(&mut self, attrs: Attrs) -> u16 {
        if attrs == Attrs::DEFAULT {
            return 0;
        }
        // Fast path: the previous cell's style: a run of text under one pen.
        if self.last.0 == attrs {
            return self.last.1;
        }
        let Self { styles, map, last } = self;
        if styles.len() >= u16::MAX as usize {
            return 0;
        }
        // Spilled table: `entry` probes once for the lookup-or-insert (the
        // separate `get` + `insert` would hash the same key twice).
        if let Some(map) = map {
            let id = *map.entry(attrs).or_insert_with(|| {
                let id = styles.len() as u16;
                styles.push(attrs);
                id
            });
            *last = (attrs, id);
            return id;
        }
        // Inline table: linear scan stays allocation-free until it spills.
        if let Some(i) = styles.iter().copied().position(|a| a == attrs) {
            *last = (attrs, i as u16);
            return i as u16;
        }
        let id = styles.len() as u16;
        styles.push(attrs);
        if styles.len() >= STYLE_INTERN_MAP_AT {
            let mut new_map =
                HashMap::with_capacity_and_hasher(styles.len(), FixedState::default());
            for (i, &a) in styles.iter().enumerate() {
                new_map.insert(a, i as u16);
            }
            *map = Some(new_map);
        }
        *last = (attrs, id);
        id
    }

    /// Resolves a style id back to its [`Attrs`].
    #[inline]
    #[must_use]
    pub fn attrs(&self, id: u16) -> Attrs {
        self.styles
            .get(id as usize)
            .copied()
            .unwrap_or(Attrs::DEFAULT)
    }

    /// The full style table (for the render hot loops); `&styles` also works
    /// via the [`Deref`](std::ops::Deref) impl.
    #[inline]
    pub fn slice(&self) -> &[Attrs] {
        &self.styles
    }

    /// The number of interned styles (including the blank id 0).
    #[inline]
    pub const fn len(&self) -> usize {
        self.styles.len()
    }

    /// Whether the style table is empty (no interned styles).
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    /// Drop every style except the blank id 0.
    pub fn reset(&mut self) {
        self.styles.truncate(1);
        self.map = None;
        self.last = (Attrs::DEFAULT, 0);
    }

    /// Replace the table wholesale (mark-and-sweep compaction). Reuses the
    /// existing `styles` storage (clear + `extend_from_slice`) so a compacted
    /// table keeps its capacity and the next growth does not reallocate.
    pub fn rebuild(&mut self, styles: &[Attrs]) {
        if styles.len() >= STYLE_INTERN_MAP_AT {
            let mut map = HashMap::with_capacity_and_hasher(styles.len(), FixedState::default());
            for (i, &attrs) in styles.iter().enumerate() {
                map.insert(attrs, i as u16);
            }
            self.map = Some(map);
        } else {
            self.map = None;
        }
        self.styles.clear();
        self.styles.extend(styles);
        self.last = (Attrs::DEFAULT, 0);
    }
}

impl Default for StyleSet {
    /// The canonical empty table.
    ///
    /// The blank style at id 0 (not an empty `Vec`, which would let the first
    /// interned style collide with id 0).
    fn default() -> Self {
        Self::new()
    }
}

impl core::ops::Deref for StyleSet {
    type Target = [Attrs];

    fn deref(&self) -> &[Attrs] {
        self.styles.as_ref()
    }
}
