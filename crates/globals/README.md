# jetfish_globals

<!-- cargo-rdme start -->

Process-wide runtime flags, knobs, and shared primitives.

Holds the blink and resize phases, the runtime overrides, debounce, line
height, scrollback, and the std lock/env helpers. The atomics are `no_std`.
The rest is behind the default `std` feature.

# Examples

The flags are process-wide atomics, read and written through [`Phase`](https://docs.rs/jetfish_globals/latest/jetfish_globals/blink/struct.Phase.html):

```rust
use jetfish_globals::Phase;

Phase::set_resizing(true);
assert!(Phase::is_resizing());
Phase::set_resizing(false);
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
