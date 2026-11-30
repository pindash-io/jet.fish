# jetfish_text

<!-- cargo-rdme start -->

Text to GPU glyphs: parley layout collection, `vello_cpu` rasterization,
and the shared glyph atlas.

Every module is private; the crate exposes one flat surface, so a consumer
never names a module path.

- `collect`: parley lines to positioned glyph runs.
- `font`: `FontManager`, the process-wide parley `FontContext` and the
  terminal font stack.
- `primitive`: the three GPU primitives (glyph, image, path shape).
- `glyph`: the glyph-fit math and the atlas cache keys.
- `raster`: the shared `Raster` state, the drain, and the quad build.
- `line_text`: char boundaries, line ranges, and the span remap.
- `config`: the atlas size and the emoji cell inset.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/license-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
