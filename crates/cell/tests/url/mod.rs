// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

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
    let (_, _, url) = url_at(text, 6).unwrap();
    assert_eq!(url, "https://example.com");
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
