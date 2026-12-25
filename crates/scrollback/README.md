# jetfish_scrollback

<!-- cargo-rdme start -->

Disk-backed append-only memory-mapped scrollback archive.

A [`ScrollbackLog`](https://docs.rs/jetfish_scrollback/latest/jetfish_scrollback/mmap/struct.ScrollbackLog.html) stores `(seq, content)` rows after a 64-byte header,
appends them to an mmap-backed file, and binary-searches its rebuilt offset
index to fetch by sequence number. Cold pages are `madvise`d away.

# Examples

Open a fresh archive, append a line, and fetch it back by sequence number:

```rust
use jetfish_scrollback::ScrollbackLog;

let mut log = ScrollbackLog::open_unique()?;
log.insert(0, "first line")?;
assert_eq!(log.len(), 1);
assert_eq!(log.fetch_line(0).as_deref(), Some("first line"));
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
