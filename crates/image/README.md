# jetfish_image

<!-- cargo-rdme start -->

Image protocol decoders: kitty graphics (`DCS q` / `APC _G`), DEC sixel,
and iTerm2 inline images. Decoding only; the host owns rasterization.

# Features

The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:

- `kitty` (enabled by default): kitty graphics protocol.
- `iterm2` (enabled by default): iTerm2 inline images.
- `sixel` (enabled by default): DEC sixel graphics.
- `simple` (enabled by default): lightweight PNG decoder.
- `png`/`jpeg`/`gif`/`webp`: format decoders through the `image` crate.
<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
