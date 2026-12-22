# jetfish_window

<!-- cargo-rdme start -->

Window, tab and split shell with the overlay scrollbar.

Rendering is in `jetfish_gpu`: hosts implement `jetfish_engine::TextEngine`
to turn a layout into `jetfish_primitive::Primitive` quads, and the shared
glyph atlas is drained through `jetfish_text::Raster::drain`.

# Features

- `hotpath`: per-call hotpath instrumentation.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
