// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Desktop-notification parsing for OSC 99 and OSC 777.
//!
//! Parse-only; the host owns displaying the [`Notification`].

/// A parsed desktop-notification request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Notification {
    /// The title.
    pub title: String,
    /// The body.
    pub body: String,
}

/// Parses an OSC 99 payload; metadata is colon-separated `key=value`. Returns
/// `None` for the `p=?` capability query.
#[must_use]
pub fn parse_osc99(params: &[&[u8]]) -> Option<Notification> {
    let prop = parse_metadata(params.get(2).copied().unwrap_or(b""));
    let prop = prop.as_deref();
    if prop == Some("?") {
        return None;
    }
    let text = lossy(params, 1);
    let mut notification = Notification::default();
    match prop {
        Some("body") => notification.body = text,
        _ => notification.title = text,
    }
    Some(notification)
}

/// Parses an OSC 777 (urxvt `notify`) payload
/// (`ESC ] 777 ; notify ; title ; body st`).
#[must_use]
pub fn parse_osc777(params: &[&[u8]]) -> Option<Notification> {
    if params.get(1).copied() != Some(b"notify") {
        return None;
    }
    Some(Notification {
        title: lossy(params, 2),
        body: lossy(params, 3),
    })
}

/// UTF-8-lossy decode of the byte slice at `index` (`""` when absent).
#[inline]
fn lossy(params: &[&[u8]], index: usize) -> String {
    String::from_utf8_lossy(params.get(index).copied().unwrap_or(b"")).into_owned()
}

/// Extract the `p=` property from an OSC 99 metadata string.
fn parse_metadata(metadata: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(metadata);
    for field in s.split(':') {
        if let Some(("p", value)) = field.split_once('=') {
            return Some(value.to_string());
        }
    }
    None
}

#[cfg(test)]
#[path = "../tests/notification/mod.rs"]
mod tests;
