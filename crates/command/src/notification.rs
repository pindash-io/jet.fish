// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Desktop-notification parsing for `OSC 99` and `OSC 777`.
//!
//! Parse-only. The host owns displaying the [`Notification`].

use compact_str::CompactString;

/// A parsed desktop-notification request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Notification {
    /// The title, if present.
    pub title: Option<CompactString>,
    /// The body, if present.
    pub body: Option<CompactString>,
}

impl Notification {
    /// Parses an `OSC 99` payload.
    ///
    /// Metadata is colon-separated `key=value`. Returns `None` for the `p=?`
    /// capability query.
    #[must_use]
    pub fn parse_osc99(body: &[&[u8]]) -> Option<Self> {
        let prop = metadata_prop(body.get(1)?);
        let text = opt(body, 0);
        match prop {
            // `p=?` asks which properties are supported; a notification would be wrong.
            Some(b"?") => None,
            Some(b"body") => Some(Self { title: None, body: text }),
            _ => Some(Self { title: text, body: None }),
        }
    }

    /// Parses an `OSC 777`, urxvt `notify`, payload.
    ///
    /// `ESC ] 777 ; notify ; title ; body st`.
    #[must_use]
    pub fn parse_osc777(body: &[&[u8]]) -> Option<Self> {
        if !matches!(body.first(), Some(&b"notify")) {
            return None;
        }
        Some(Self { title: opt(body, 1), body: opt(body, 2) })
    }
}

/// Decodes the byte slice at `index` as UTF-8, lossy, `None` when absent.
#[inline]
fn opt(params: &[&[u8]], index: usize) -> Option<CompactString> {
    params.get(index).copied().map(CompactString::from_utf8_lossy)
}

/// Extracts the `p=` value from `OSC 99` metadata, `i=id:p=title`.
fn metadata_prop(metadata: &[u8]) -> Option<&[u8]> {
    metadata.split(|&b| b == b':').find_map(|f| f.strip_prefix(b"p="))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc99_title_and_body() {
        let n = Notification::parse_osc99(&[b"Crush", b"i=crush-1:p=title"]).unwrap();
        assert_eq!(n.title.as_deref(), Some("Crush"));
        assert_eq!(n.body, None);

        let n = Notification::parse_osc99(&[b"hello", b"i=crush-1:p=body"]).unwrap();
        assert_eq!(n.title, None);
        assert_eq!(n.body.as_deref(), Some("hello"));
    }

    #[test]
    fn osc99_query_is_not_a_notification() {
        // `p=?` is the capability probe, not a notify.
        assert_eq!(Notification::parse_osc99(&[b"", b"i=id:p=?"]), None);
    }

    #[test]
    fn osc777_notify() {
        let n = Notification::parse_osc777(&[b"notify", b"Crush", b"hello"]).unwrap();
        assert_eq!(n.title.as_deref(), Some("Crush"));
        assert_eq!(n.body.as_deref(), Some("hello"));
        assert_eq!(Notification::parse_osc777(&[b"other"]), None);
    }
}
