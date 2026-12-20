// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Reader-thread wake callback and its shared slot.

/// The callback invoked from a reader thread when new data arrives.
pub type WakeCallback = alloc::sync::Arc<dyn Fn() + Send + Sync>;
