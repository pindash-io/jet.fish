# jetfish_image

<!-- cargo-rdme start -->

Sixel, kitty graphics, and iTerm2 inline image decoders.

Decoding only: the parsers turn terminal image payloads into RGBA pixel
buffers, and the host owns rasterization.

# Features

- `kitty` (default): the kitty graphics protocol (`DCS q` / `APC _G`).
- `iterm2` (default): iTerm2 inline images (`OSC 1337;File=…`).
- `sixel` (default): DEC sixel graphics (`DCS q`).
- `simple` (default): a lightweight PNG decoder plus a SIMD box resize
  (implies `std`).
- `png`/`jpeg`/`gif`/`webp`: format decoders through the `image` crate
  (each implies `std`).
- `std` (default): the standard library; required by `simple`, the format
  features, and `decode_kitty_file`.

A decode backend is required — `simple` or one of the
`png`/`jpeg`/`gif`/`webp` features — since the kitty and iTerm2 parsers
decode PNG payloads through it.

# Examples

Parse an iTerm2 inline image:

```rust
use jetfish_image::parse_iterm2;

let params: [&[u8]; 2] = [b"1337", b"File=inline=1:AAAA"];
let img = parse_iterm2(&params).unwrap();
assert_eq!(img.bytes, vec![0, 0, 0]);
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
