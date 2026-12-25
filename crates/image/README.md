# jetfish_image

<!-- cargo-rdme start -->

Sixel, kitty graphics, and iTerm2 inline image decoders.

Decoding only: the parsers turn terminal image payloads into `RGBA` pixel
buffers, and the host owns rasterization.

# Features

- `kitty`, default, the kitty graphics protocol, `DCS q` / `APC _G`,
  implies `std` and the lightweight `PNG` decoder.
- `iterm2`, default, iTerm2 inline images, `OSC 1337;File=...`, implies
  `std` and the lightweight `PNG` decoder.
- `sixel`, default, DEC sixel graphics, `DCS q`.
- `simple`, default, a SIMD box resize, implies `std`.
- `png`/`jpeg`/`gif`/`webp`: format decoders through the `image` crate,
  each implies `std` and the `format` meta-feature.
- `format`, the `image`-crate format backend, implied by
  `png`/`jpeg`/`gif`/`webp`.
- `std`, default, the standard library, required by `simple`, `kitty`,
  `iterm2`, and the format features.

The `kitty` and `iterm2` protocols decode `PNG` through the lightweight
`png`-crate decoder, or the `image`-crate format backend when a
`png`/`jpeg`/`gif`/`webp` feature is enabled.

# Examples

Parse an iTerm2 inline image:

```rust
use jetfish_image::iterm2::parse;

let body: [&[u8]; 1] = [b"File=inline=1:AAAA"];
let img = parse(&body).unwrap();
assert_eq!(img.bytes, vec![0, 0, 0]);
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
