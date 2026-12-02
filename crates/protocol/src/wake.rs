// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The reader-thread wake callback and its shared slot.

/// Callback invoked from a reader thread when new data arrives.
pub type WakeCallback = std::sync::Arc<dyn Fn() + Send + Sync>;
/// Shared slot holding the current wake callback.
pub type WakeSlot = std::sync::Arc<std::sync::Mutex<Option<WakeCallback>>>;
