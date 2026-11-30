# jetfish_protocol

<!-- cargo-rdme start -->

Screen-agnostic primitives: SGR attributes and spans, the cell-width
model, text helpers, geometry, tab stops, and the dynamic palette. The
command model lives in `jetfish_command`; the screen models implement it.

Some key types are:

- `Attrs` is a cell's packed SGR attributes, `Style` their projection.
- `Spans` is a line's sorted color spans.
- `Palette` interns every color a screen can name into one id space.
- `Grid` and the `geometry` helpers are the viewport arithmetic.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/license-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
