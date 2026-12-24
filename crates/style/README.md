# jetfish_style

<!-- cargo-rdme start -->

`SGR` text attributes and color resolution.

Provides pen and span styles, `DECCARA` rectangle flags, and `SGR` color
resolution.

# Examples

[`Attrs`](https://docs.rs/jetfish_style/latest/jetfish_style/attrs/struct.Attrs.html) is a packed pen. Each `with_*` builder returns a new pen:

```rust
use jetfish_style::Attrs;

let attrs = Attrs::DEFAULT.with_bold(true).with_italic(true);
assert!(attrs.bold());
assert!(attrs.italic());
assert!(!attrs.inverse());
```

<!-- cargo-rdme end -->


## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
