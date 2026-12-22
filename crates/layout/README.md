# jetfish_layout

<!-- cargo-rdme start -->

Parley layout builders, run collection, raster orchestration.

Builds the per-line parley layouts, collects their cell-aware runs, and
orchestrates glyph rasterization.

# Examples

[`ligature_pair`](https://docs.rs/jetfish_layout/latest/jetfish_layout/ligature/fn.ligature_pair.html) reports whether two adjacent cells form a programming
ligature:

```rust
use jetfish_layout::ligature_pair;

assert!(ligature_pair('=', '>'));
assert!(!ligature_pair('a', 'b'));
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../license-apache) or
  <http://www.apache.org/licenses/license-2.0>)
- MIT license ([LICENSE-MIT](../../license-mit) or <http://opensource.org/licenses/MIT>)

at your option.
