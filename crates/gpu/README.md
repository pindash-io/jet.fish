# jetfish_gpu

<!-- cargo-rdme start -->

wgpu renderer.

Vertex-buffer instancing over three pipelines (glyph, path, image), sampling
the RGBA8 atlas pages and a separate image atlas.

# Examples

[`grid_vscale`](https://docs.rs/jetfish_gpu/latest/jetfish_gpu/frame/fn.grid_vscale.html) reports the grid's vertical stretch, currently always 1.0:

```rust
use jetfish_gpu::grid_vscale;

assert_eq!(grid_vscale(false, 0.0, 0.0, false, false), 1.0);
assert_eq!(grid_vscale(true, 0.0, 0.0, false, false), 1.0);
```

# Features

- `hotpath`: per-call hotpath instrumentation.

<!-- cargo-rdme end -->


## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
