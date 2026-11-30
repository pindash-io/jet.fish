# jetfish_scrollback

<!-- cargo-rdme start -->

Disk-backed scrollback archive: an append-only mmap'd log. [`ScrollbackLog`](https://docs.rs/jetfish_scrollback/latest/jetfish_scrollback/mmap/struct.ScrollbackLog.html)
stores `(seq, content)` lines; head retention advances the offset for every
line but stores only the `seq < limit` head.

A small in-memory offset index, rebuilt by one scan on open, turns range
and single fetches into binary searches.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/license-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
