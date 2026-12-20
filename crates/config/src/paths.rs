// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Config and theme directory resolution.

use std::path::PathBuf;

/// Returns the theme directory (`~/.config/jetfish/themes`).
#[must_use]
pub fn user_themes_dir() -> PathBuf {
    config_base_dir().join("themes")
}

/// Returns the theme search order, which is the user's directory alone.
#[must_use]
pub fn theme_dirs() -> Vec<PathBuf> {
    vec![user_themes_dir()]
}

/// Returns the config base directory.
///
/// `$JETFISH_CONFIG_DIR`, else `~/.config/jetfish`.
pub(crate) fn config_base_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("JETFISH_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    std::env::home_dir().unwrap_or_default().join(".config").join("jetfish")
}
