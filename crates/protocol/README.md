# jetfish_protocol

<!-- cargo-rdme start -->

Screen-agnostic terminal primitives.

Span and cell-width model, text helpers, hashing, and the shared runtime
knobs. `SGR` attrs live in `jetfish_style`, colors in `jetfish_color`, and
grid geometry in `jetfish_geometry`.

Some key types are:

- [`Span`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/span/struct.Span.html)/[`Spans`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/span/struct.Spans.html) are a line's sorted color spans.
- [`Hyperlink`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/hyperlink/struct.Hyperlink.html) is an `OSC 8` link target.
- [`Debounce`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/debounce/struct.Debounce.html) is the input/layout quiet-gap tuning.
- [`Activity`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/activity/enum.Activity.html) and [`Progress`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/progress/enum.Progress.html) drive title/spinner updates.

# Examples

[`Debounce`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/debounce/struct.Debounce.html) tunes when a burst of input is interactive:

```rust
use jetfish_protocol::Debounce;
use core::time::Duration;

let d = Debounce::DEFAULT;
// A small burst (a keypress) is always interactive.
assert!(d.is_interactive(Duration::from_millis(0), 10));
// A large burst with no quiet gap is a continuous stream.
assert!(!d.is_interactive(Duration::from_millis(0), 1000));
```

# Features

- `simd` (enabled by default): SIMD parser and width dispatch.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

