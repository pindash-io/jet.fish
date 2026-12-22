# jetfish_shell

<!-- cargo-rdme start -->

Main and alternate buffer shell.

[`Screen`](https://docs.rs/jetfish_shell/latest/jetfish_shell/screen/dual/struct.Screen.html) over [`ScreenShared`](https://docs.rs/jetfish_shell/latest/jetfish_shell/shared/struct.ScreenShared.html), embedded by `jetfish_cell`'s
`CellScreen`.

The shell is `no_std` + `alloc`; the image features imply `std`.

# Features

- `kitty`, enabled by default, kitty graphics protocol.
- `iterm2`, enabled by default, iTerm2 inline images.
- `sixel`, enabled by default, DEC sixel graphics.
- `simd`, enabled by default, SIMD parser dispatch.
- `std`, enabled by default, the decoded terminal images.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
