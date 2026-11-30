# jetfish_text

<!-- cargo-rdme start -->

Text to GPU glyphs: parley layout collection, `vello_cpu` rasterization,
and the shared glyph atlas.

Some key types are:

- `FontManager` is the process-wide parley font database and the metrics.
- `Raster` is the glyph atlas and the drain that fills it.
- `collect_glyph_runs` turns a parley line into glyph runs.
- `Primitive` is what a laid-out line becomes: glyph, image, or shape.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/license-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
