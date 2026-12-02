# jetfish_window

<!-- cargo-rdme start -->

Window shell: the window/tab/split shell and the overlay scrollbar;
rendering is in `jetfish_gpu`. Hosts implement `jetfish_engine::TextEngine`
to turn layout into `jetfish_primitive::Primitive` quads; the shared glyph
atlas is drained through `jetfish_text::Raster::drain`.

# Features

The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:

- `hotpath`: per-call hotpath instrumentation.
<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
