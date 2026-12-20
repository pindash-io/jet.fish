# jetfish_geometry

<!-- cargo-rdme start -->

Terminal grid geometry and font metrics.

Grid coordinates, margins, padding, tab stops, scroll motion and font
configuration.

# Examples

Convert between cell-grid and physical-pixel coordinates:

```rust
use glam::{UVec2, Vec2};
use jetfish_geometry::cells_to_px;

let px = cells_to_px(UVec2::new(2, 3), Vec2::new(10.0, 20.0));
assert_eq!(px, Vec2::new(20.0, 60.0));
```

<!-- cargo-rdme end -->


## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
