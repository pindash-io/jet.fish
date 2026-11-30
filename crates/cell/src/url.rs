// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Plain-text URL detection for Option+hover / Option+click.
//!
//! OSC 8 is the authoritative hyperlink source; this is the fallback for
//! shells that print bare `https://…` / `www.…` text without wrapping it in
//! an OSC 8 sequence.

/// Characters that terminate a URL token. Whitespace and control chars are
/// handled separately; these are the visible delimiters that are never part
/// of a URL.
fn is_url_break(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c, '<' | '>' | '"' | '\'' | '`')
}

/// Strip trailing punctuation that is unlikely to be part of the URL.
fn trim_trailing(token: &str) -> &str {
    token.trim_end_matches([',', ';', ':', '!', '?', '.', ')', ']', '}', '\''])
}

/// Whether `url` is an absolute hierarchical URL (`scheme://…`) or a
/// `www.…` host (implicit `https://`). The [`url`] parser rejects malformed
/// URLs (empty host, invalid chars) and, with the `://` requirement, keeps
/// prose like `note:this` from matching.
fn is_url(url: &str) -> bool {
    let candidate: std::borrow::Cow<'_, str> = if url.starts_with("www.") {
        std::borrow::Cow::Owned(format!("https://{url}"))
    } else if url.contains("://") {
        std::borrow::Cow::Borrowed(url)
    } else {
        return false;
    };
    url::Url::parse(&candidate).is_ok()
}

/// The URL token containing `char_idx` (a character index, not a byte
/// offset). Returns `(start_char, end_char, url)` with the URL trimmed of
/// trailing punctuation, or `None` when `char_idx` is not inside a URL.
#[must_use]
pub(crate) fn url_at(
    text: &str,
    char_idx: usize,
) -> Option<(usize, usize, &str)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let ci = char_idx.min(chars.len().saturating_sub(1));
    let (_byte, c) = chars.get(ci)?;
    // A whitespace/delimiter cell is never part of a URL, even directly after
    // one.
    if is_url_break(*c) {
        return None;
    }

    // Walk outward from `ci` to the token boundaries.
    let mut start = ci;
    while start > 0 && !is_url_break(chars[start - 1].1) {
        start -= 1;
    }
    let mut end = ci;
    while end < chars.len() && !is_url_break(chars[end].1) {
        end += 1;
    }

    let token_start = chars[start].0;
    let token_end = chars.get(end).map_or(text.len(), |(b, _)| *b);
    let token = &text[token_start..token_end];
    let url = trim_trailing(token);
    if !is_url(url) {
        return None;
    }

    let url_start = token_start + (token.len() - url.len());
    let url_end = url_start + url.len();
    let start_char = chars.iter().position(|(b, _)| *b == url_start)?;
    let end_char =
        chars.iter().position(|(b, _)| *b == url_end).unwrap_or(chars.len());
    Some((start_char, end_char, url))
}

#[cfg(test)]
#[path = "../tests/url/mod.rs"]
mod tests;
