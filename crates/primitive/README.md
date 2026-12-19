# jetfish_primitive

<!-- cargo-rdme start -->

GPU draw primitives for glyphs, images and shapes.

Each is a quad, discriminated by the pipeline that draws it.

# Examples

Build cursor and scrollbar shapes:

```rust
use jetfish_primitive::Primitive;

let cursor = Primitive::solid(0.0, 0.0, 10.0, 20.0, 0xff0000ff);
core::assert_matches!(cursor, Primitive::Path(_));
let thumb = Primitive::rounded(0.0, 0.0, 6.0, 30.0, 0xffffffff);
core::assert_matches!(thumb, Primitive::Path(_));
```

<!-- cargo-rdme end -->


## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
