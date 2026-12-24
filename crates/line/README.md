# jetfish_line

<!-- cargo-rdme start -->

Terminal cell and line storage.

A [`Line`](https://docs.rs/jetfish_line/latest/jetfish_line/line/enum.Line.html) row is either the append-optimized [`ClusteredLine`](https://docs.rs/jetfish_line/latest/jetfish_line/clustered/clustered_line/struct.ClusteredLine.html) shape or the
random-access [`Materialized`](https://docs.rs/jetfish_line/latest/jetfish_line/materialized/struct.Materialized.html) cell grid, both built from packed 8-byte
[`Cell`](https://docs.rs/jetfish_line/latest/jetfish_line/cell/struct.Cell.html)s.

# Examples

A [`Cell`](https://docs.rs/jetfish_line/latest/jetfish_line/cell/struct.Cell.html) is a packed glyph or a pad. A pad is not a base for a mark:

```rust
use jetfish_line::Cell;

let pad = Cell::null();
let space = Cell::space(0, false);
assert!(pad.is_pad());
assert!(!space.is_pad());
assert_eq!(pad.ch(), ' ');
assert_eq!(space.ch(), ' ');
```

A [`Line`](https://docs.rs/jetfish_line/latest/jetfish_line/line/enum.Line.html) row is append-optimized when clustered, and random-access once
materialized:

```rust
use jetfish_line::{Cell, Line};

let clustered = Line::new();
assert!(!clustered.is_cells());

let grid = Line::cells(vec![Cell::space(0, false); 3]);
assert!(grid.is_cells());
assert_eq!(grid.len(), 3);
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
