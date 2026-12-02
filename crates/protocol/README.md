# jetfish_protocol

<!-- cargo-rdme start -->

Screen-agnostic primitives: the span and cell-width model, text
helpers, hashing, and shared runtime knobs. SGR attrs live in
`jetfish_style`, colors in `jetfish_color`, and grid geometry in
`jetfish_geometry`.

Some key types are:

- `Span`/`Spans` are a line's sorted color spans.
- `Hyperlink` is an OSC 8 link target.
- `Debounce` is the input/layout quiet-gap tuning.
- `Activity` and `Progress` drive title/spinner updates.

# Features

The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:

- `simd` (enabled by default): SIMD parser and width dispatch.
<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

