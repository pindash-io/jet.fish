# jetfish_color

<!-- cargo-rdme start -->

Terminal color system, palette and theme.

Provides the dynamic [`Palette`](https://docs.rs/jetfish_color/latest/jetfish_color/palette/struct.Palette.html), the base16/xterm color tables, the
[color256 CIELAB generation], the shared [`Theme`](https://docs.rs/jetfish_color/latest/jetfish_color/theme/struct.Theme.html), and palette resolution.

# Examples

The baked tables are packed as `0xRRGGBBAA`:

```rust
use jetfish_color::{base16_palette, standard_xterm_extended};

let base16 = base16_palette();
let xterm = standard_xterm_extended();
assert_eq!(base16.len(), 16);
assert_eq!(xterm.len(), 240);
```

[color256 CIELAB generation]: <https://gist.github.com/jake-stewart/0a8ea46159a7da2c808e5be2177e1783>

<!-- cargo-rdme end -->


## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
