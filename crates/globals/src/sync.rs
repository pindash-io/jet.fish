// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared synchronization helpers.

use std::sync::{Mutex, MutexGuard};

/// Locks `mutex`. Treats a poisoned lock as an unrecoverable invariant
/// violation, the writer panicked mid-update.
#[inline]
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
