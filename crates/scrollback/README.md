# jetfish_scrollback

<!-- cargo-rdme start -->

Disk-backed append-only memory-mapped scrollback archive.

A `ScrollbackLog` stores `(seq, content)` rows after a 64-byte header,
appends them to an mmap-backed file, and binary-searches its rebuilt offset
index to fetch by sequence number. Cold pages are `madvise`d away.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
