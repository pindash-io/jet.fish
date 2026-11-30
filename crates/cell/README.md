# jetfish_cell

<!-- cargo-rdme start -->

The cell-grid terminal: [`CellScreen`](https://docs.rs/jetfish_cell/latest/jetfish_cell/struct.CellScreen.html) (the grid) and
[`CellTerm`](https://docs.rs/jetfish_cell/latest/jetfish_cell/struct.CellTerm.html) (the engine shell).

Every module is private; the crate exposes one flat surface.

- `screen`: the grid, its apply/edit passes, and the `Command` executor.
- `line`: the `Line` row type, clustered and materialized.
- `term`: `CellTerm` and its layout cache.
- `backend`: the engine backend that spawns a `CellTerm`.
- `cell_extend`: the extension trait hosts implement over the grid.
- `url`: OSC 8 hyperlink lookup over the visible grid.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/license-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
