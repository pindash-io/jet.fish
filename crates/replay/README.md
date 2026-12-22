# jetfish_replay

<!-- cargo-rdme start -->

`VT` conformance and replay.

Replays byte streams through `vtty` into a [`jetfish_cell::CellScreen`](https://docs.rs/jetfish_cell/latest/jetfish_cell/screen/struct.CellScreen.html),
draws the reconstructed screen, and generates synthetic PTY streams.

# Examples

`generate::scenarios` or `generate::random_bytes` produce a byte stream,
[`chunkify`](https://docs.rs/jetfish_replay/latest/jetfish_replay/chunk/fn.chunkify.html) timestamps it and [`replay`](https://docs.rs/jetfish_replay/latest/jetfish_replay/fn.replay.html) feeds it through [`vtty::Parser`](https://docs.rs/vtty/latest/vtty/parser/struct.Parser.html)
into a [`jetfish_cell::CellScreen`](https://docs.rs/jetfish_cell/latest/jetfish_cell/screen/struct.CellScreen.html) that [`draw`](https://docs.rs/jetfish_replay/latest/jetfish_replay/dump/fn.draw.html) renders for inspection.

Fixtures live in `tests/fixtures/{apps,conformance}`. Regenerate a baseline
with `UPDATE_SNAPSHOTS=1 cargo test -p jetfish_replay`.

```rust
use jetfish_replay::{chunkify, draw, replay};

let chunks = chunkify(b"hello\r\nworld", 5, 10);
let screen = replay(&chunks, 80, 24);
assert!(!draw(&screen).is_empty());
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
