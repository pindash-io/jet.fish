# jetfish_log

<!-- cargo-rdme start -->

Diagnostic logging for the terminal.

Installs a logger that reports spans to stderr, with the log level
following `RUST_LOG`.

# Examples

[`escape_bytes`](https://docs.rs/jetfish_log/latest/jetfish_log/log/fn.escape_bytes.html) renders a byte stream as printable or escaped text:

```rust
use jetfish_log::escape_bytes;

let escaped = escape_bytes(b"\x1b[2J");
assert_eq!(escaped.as_str(), "\\x1b[2J");
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
