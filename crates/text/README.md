# jetfish_text

<!-- cargo-rdme start -->

Font, glyph raster, and the glyph atlas.

- `parley`: shapes the line.
- `skrifa`: reads the font's metrics, bitmap tables and variation axes.
- `glifo`: owns the glyph atlas and its cache keys.
- `vello_cpu`: rasterizes a glyph into an atlas page.

Some key types are:

- [`FontManager`](https://docs.rs/jetfish_text/latest/jetfish_text/font/struct.FontManager.html) is the process-wide parley font database and the metrics.
- [`Raster`](https://docs.rs/jetfish_text/latest/jetfish_text/raster/state/struct.Raster.html) is the glyph atlas and the drain that fills it.
- [`GlyphRunInfo`](https://docs.rs/jetfish_text/latest/jetfish_text/collect/runs/struct.GlyphRunInfo.html) is a positioned run's cell-aware metadata.
- `jetfish_primitive::Primitive` is what a laid-out line becomes: glyph,
  image, or shape.

# Features

- `std`, enabled by default, the host-bound surface: font discovery and the
  shared glyph atlas. Disable for a `no_std` + `alloc` build of the
  glyph/font data types.
- `complex_scripts`: dictionary line breaking for CJK/Thai/Khmer, ~3 MB.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

