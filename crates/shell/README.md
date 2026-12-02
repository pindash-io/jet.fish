# jetfish_shell

<!-- cargo-rdme start -->

Main and alternate buffer shell.

`Screen` over `ScreenShared`, embedded by `jetfish_cell`'s
`CellScreen`.

# Features

The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:

- `kitty` (enabled by default), `iterm2` (enabled by default), `sixel`
(enabled by default): image protocol forwarding.
- `simd` (enabled by default): SIMD parser dispatch.
<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
