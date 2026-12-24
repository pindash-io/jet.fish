// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Plain-text URL detection for `Option+hover` / `Option+click`.
//!
//! `OSC 8` is the authoritative hyperlink source. This is the fallback for
//! shells that print bare `https://...` / `www....` text without wrapping it in
//! an `OSC 8` sequence.

/// Returns the URL token containing `char_idx`, a character index, not a byte
/// offset, as `(start_char, end_char, url)` with the URL trimmed of trailing
/// punctuation, or `None` when `char_idx` is not inside a URL.
#[must_use]
pub fn url_at(text: &str, char_idx: usize) -> Option<(usize, usize, &str)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let ci = char_idx.min(chars.len().saturating_sub(1));
    // A whitespace/delimiter cell is never part of a URL, even directly after
    // one.
    if is_url_break(chars.get(ci)?.1) {
        return None;
    }

    let (start, end) = token_range(&chars, ci)?;
    let token = text.get(chars.get(start)?.0..chars.get(end).map_or(text.len(), |(b, _)| *b))?;
    let (off, url) = url_within(token)?;
    // The pointer must be at or past the URL's start; a hit on trailing
    // punctuation still reports the trimmed URL.
    let url_start = start + token.get(..off)?.chars().count();
    (ci >= url_start).then(|| (url_start, url_start + url.chars().count(), url))
}

/// Returns the token's char range `(start, end)` containing `ci`.
fn token_range(chars: &[(usize, char)], ci: usize) -> Option<(usize, usize)> {
    // The token spans the last break before `ci` to the first break at/after it.
    let start = chars.get(..ci)?.iter().rposition(|&(_, c)| is_url_break(c)).map_or(0, |i| i + 1);
    let end =
        chars.get(ci..)?.iter().position(|&(_, c)| is_url_break(c)).map_or(chars.len(), |i| ci + i);
    Some((start, end))
}

/// Returns `true` if `c` terminates a URL token.
const fn is_url_break(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '`')
}

/// Strips trailing punctuation that is unlikely to be part of the URL.
fn trim_trailing(token: &str) -> &str {
    token.trim_end_matches([',', ';', ':', '!', '?', '.', ')', ']', '}', '\''])
}

/// Returns `true` if `url` is an absolute hierarchical URL, `scheme://...` or a
/// `www....` host with an implicit `https://`.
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

/// Walks back over scheme chars to the scheme start.
fn scheme_start(before: &str) -> usize {
    before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
        .map_or(0, |i| i + 1)
}

/// Returns `(byte_offset, url)` of the URL inside `token`, or `None`.
fn url_within(token: &str) -> Option<(usize, &str)> {
    let trimmed = trim_trailing(token);
    if is_url(trimmed) {
        return Some((0, trimmed));
    }
    let start = token
        .split_once("://")
        .map(|(before, _)| scheme_start(before))
        .or_else(|| token.find("www."))?;
    let url = trim_trailing(token.get(start..)?);
    is_url(url).then_some((start, url))
}

#[cfg(test)]
mod tests {
    use super::url_at;

    #[test]
    fn detects_plain_urls() {
        let text = "❯ # https://x.com/home";
        let (start, end, url) = url_at(text, 4).unwrap();
        assert_eq!(url, "https://x.com/home");
        assert_eq!((start, end), (4, 22));
        assert_eq!(url_at(text, 0), None);
        assert_eq!(url_at(text, 5), Some((4, 22, "https://x.com/home")));
    }

    #[test]
    fn strips_trailing_punctuation() {
        let text = "see https://example.com, ok";
        let (start, end, url) = url_at(text, 6).unwrap();
        assert_eq!(url, "https://example.com");
        assert_eq!((start, end), (4, 23));
    }

    #[test]
    fn trailing_dot_is_outside_the_range() {
        let text = "https://example.com.";
        let (start, end, url) = url_at(text, 6).unwrap();
        assert_eq!(url, "https://example.com");
        assert_eq!((start, end), (0, 19), "the dot must stay outside the URL");
        // A hit on the trailing dot still reports the trimmed URL.
        assert_eq!(url_at(text, 19), Some((0, 19, "https://example.com")));
    }

    #[test]
    fn trailing_dot_in_a_path_is_kept() {
        let text = "https://www.superlogical.com/rex/docs/build/program-status.";
        let (start, end, url) = url_at(text, 20).unwrap();
        assert_eq!(url, "https://www.superlogical.com/rex/docs/build/program-status");
        assert_eq!((start, end), (0, 58));
    }

    #[test]
    fn trailing_space_is_not_part_of_the_url() {
        let text = "https://example.com ";
        // The URL ends before the space; the space cell must not report it.
        assert_eq!(url_at(text, 19), None);
        assert_eq!(url_at(text, 6), Some((0, 19, "https://example.com")));
    }

    #[test]
    fn keeps_query_and_fragment() {
        let text = "https://example.com?a=1#frag";
        let (_, _, url) = url_at(text, 6).unwrap();
        assert_eq!(url, "https://example.com?a=1#frag");
    }

    #[test]
    fn keeps_port() {
        let text = "https://example.com:8080/path";
        let (_, _, url) = url_at(text, 6).unwrap();
        assert_eq!(url, "https://example.com:8080/path");
    }

    #[test]
    fn detects_a_markdown_link_url() {
        let text = "[proofs/](https://github.com/pindash-io/vtty/tree/main/proofs)";
        // The link text is not a URL; the scheme inside the parens is.
        assert_eq!(url_at(text, 3), None, "the `[proofs/]` text is not a URL");
        let (start, end, url) = url_at(text, 15).unwrap();
        assert_eq!(url, "https://github.com/pindash-io/vtty/tree/main/proofs");
        assert_eq!(&text[start..end], url, "the range must cover only the URL");
    }

    #[test]
    fn detects_a_parenthesized_url() {
        let text = "see (https://example.com/path) ok";
        let (start, end, url) = url_at(text, 6).unwrap();
        assert_eq!(url, "https://example.com/path");
        assert_eq!(&text[start..end], url);
    }

    #[test]
    fn keeps_parentheses_in_the_path() {
        // A `(` in the middle of the path is not a delimiter: the URL starts at the
        // scheme and keeps the balanced-paren path, only the trailing `)` is prose-
        // punctuation-trimmed, as before).
        let text = "https://en.wikipedia.org/wiki/Hello_(world)";
        let (start, _, url) = url_at(text, 10).unwrap();
        assert_eq!(start, 0, "the URL starts at the scheme, not the `(`");
        assert_eq!(url, "https://en.wikipedia.org/wiki/Hello_(world", "the `(` stays in the URL");
    }

    #[test]
    fn detects_any_hierarchical_scheme() {
        let text = "clone ssh://git@host/repo.git now";
        let (_, _, url) = url_at(text, 8).unwrap();
        assert_eq!(url, "ssh://git@host/repo.git");
    }

    #[test]
    fn detects_www_without_scheme() {
        let text = "open www.example.com/path";
        let (_, _, url) = url_at(text, 6).unwrap();
        assert_eq!(url, "www.example.com/path");
    }

    #[test]
    fn rejects_prose_colon_tokens() {
        // `note:this` parses as an opaque URL; the `://` requirement must reject
        // it so prose after a colon is not a hover link.
        assert_eq!(url_at("note:this", 3), None);
        assert_eq!(url_at("mailto:user@example.com", 3), None);
    }

    #[test]
    fn rejects_scheme_without_host() {
        assert_eq!(url_at("https://", 6), None);
    }
}
