# jetfish_cell

<!-- cargo-rdme start -->

Terminal grid and vt application.

`CellScreen` (the vt grid) and `CellExtend` (the extension trait
hosts implement). The render-facing terminal lives in `jetfish_term`; the
row storage lives in `jetfish_line`.

Every module is private; the crate exposes one flat surface.

# Features

The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:

- `kitty` (enabled by default): kitty graphics protocol.
- `iterm2` (enabled by default): iTerm2 inline images.
- `sixel` (enabled by default): DEC sixel graphics.
- `simd` (enabled by default): SIMD parser dispatch.
- `hotpath`: per-call hotpath instrumentation.
<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

