// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window actions dispatched from key chords and menu items.

/// A window action, decoded from a key chord or a menu item.
pub(crate) enum WindowAction {
    None,
    CloseWindow,
    CloseSurface,
    CloseTab,
    CloseAllWindows,
    NewWindow,
    NewTab,
    SplitRight,
    SplitLeft,
    SplitDown,
    SplitUp,
    NextSplit,
    PrevSplit,
    NextTab,
    PrevTab,
    SwitchTab(usize),
    Paste,
    ImeCommit(String),
    ImePosition,
    Copy,
    CopyCommandOutput,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ScrollToPrompt,
    ScrollToTop,
}
