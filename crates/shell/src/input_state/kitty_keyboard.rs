// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The kitty keyboard protocol state.

use alloc::vec::Vec;

use vtty::KittyFlags;

/// The kitty keyboard protocol state.
///
/// Active flags plus the push/pop stack.
#[derive(Debug, Default)]
pub struct KittyKeyboard {
    /// The flags currently in effect, top of stack.
    pub flags: KittyFlags,
    /// The flag stack for `CSI >u` / `CSI <u`.
    pub stack: Vec<KittyFlags>,
}

impl KittyKeyboard {
    /// Pushes the current flags onto the stack and activates `flags`, `CSI > flags u`.
    #[inline]
    pub fn push(&mut self, flags: u8) {
        self.stack.push(self.flags);
        self.flags = KittyFlags::from_bits_truncate(flags);
    }

    /// Sets, inserts, or removes flags, `CSI = flags ; mode u`.
    ///
    /// - `1` = assign.
    /// - `2` = OR.
    /// - `3` = and-not.
    #[inline]
    pub const fn set(&mut self, flags: u8, mode: u8) {
        let f = KittyFlags::from_bits_truncate(flags);
        self.flags = match mode {
            2 => self.flags.union(f),
            3 => self.flags.difference(f),
            _ => f,
        };
    }

    /// Pops one level, `CSI < count u`. An empty stack restores no flags.
    #[inline]
    pub fn pop(&mut self) {
        self.flags = self.stack.pop().unwrap_or(KittyFlags::empty());
    }

    /// Drops the active flags and the whole stack, `DECSTR` / `RIS`.
    #[inline]
    pub fn reset(&mut self) {
        self.flags = KittyFlags::empty();
        self.stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kitty_flags_push_and_pop_in_order() {
        let mut k = KittyKeyboard::default();
        k.push(1);
        k.push(5);
        // Pop restores the flag set that was current before each push.
        k.pop();
        assert_eq!(k.flags, KittyFlags::from_bits_truncate(1));
        k.pop();
        assert!(k.flags.is_empty());
        // Popping past the bottom leaves no flags rather than panicking.
        k.pop();
        assert!(k.flags.is_empty());
    }

    #[test]
    fn kitty_set_modes_replace_insert_and_remove() {
        let mut k = KittyKeyboard::default();
        k.set(0b0111, 1); // replace
        assert_eq!(k.flags, KittyFlags::from_bits_truncate(0b0111));
        k.set(0b1000, 2); // insert
        assert_eq!(k.flags, KittyFlags::from_bits_truncate(0b1111));
        k.set(0b0010, 3); // remove
        assert_eq!(k.flags, KittyFlags::from_bits_truncate(0b1101));
    }

    #[test]
    fn kitty_reset_drops_the_stack_not_just_the_flags() {
        let mut k = KittyKeyboard::default();
        k.push(0b1010);
        k.reset();
        assert!(k.flags.is_empty());
        // A pop after the reset must not resurrect the pushed value.
        k.pop();
        assert!(k.flags.is_empty());
    }
}
