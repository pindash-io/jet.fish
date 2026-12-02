# jetfish_text

<!-- cargo-rdme start -->

Font, glyph raster, and the glyph atlas.

`parley` shapes the line, `skrifa` measures the font, `glifo` owns the
glyph atlas, and `vello_cpu` rasterizes into it.

Some key types are:

- `FontManager` is the process-wide parley font database and the metrics.
- `Raster` is the glyph atlas and the drain that fills it.
- `GlyphRunInfo` is a positioned run's cell-aware metadata.
- `jetfish_primitive::Primitive` is what a laid-out line becomes: glyph,
image, or shape.
<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

