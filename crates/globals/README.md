# jetfish_globals

<!-- cargo-rdme start -->

Process-wide runtime flags, knobs, and shared primitives.

Holds the blink and resize phases, the bold-to-bright flag, the runtime
overrides (debounce, line height, scrollback), and the std lock/env helpers.
The atomics are `no_std`; the rest is behind the default `std` feature.

# Examples

The flags are process-wide atomics, read and written through [`Phase`](https://docs.rs/jetfish_globals/latest/jetfish_globals/blink/struct.Phase.html) and
[`Bold`](https://docs.rs/jetfish_globals/latest/jetfish_globals/bold/struct.Bold.html):

```rust
use jetfish_globals::{Bold, Phase};

Phase::set_resizing(true);
assert!(Phase::is_resizing());
Phase::set_resizing(false);

Bold::set_bright(true);
assert!(Bold::is_bright());
Bold::set_bright(false);
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
