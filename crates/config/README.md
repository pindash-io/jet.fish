# jetfish_config

<!-- cargo-rdme start -->

Application configuration and its config.toml loading.

Compiled constants and the `~/.config/jetfish/config.toml` format, which
`$JETFISH_CONFIG` overrides. Every key is optional. Absent keys keep the
default.

# Features

- `serde`, enabled by default, `config.toml` loading, `Config::load` and
  the `Deserialize` impls.
- `std`, enabled by default, the config path, file loading, and theme
  resolution. Disable for a `no_std` build of the compiled constants.

# Examples

[`Config::default`](https://docs.rs/jetfish_config/latest/jetfish_config/struct.Config.html#method.default) is a working config:

```rust
use jetfish_config::Config;

let config = Config::default();
assert!(!config.theme.bold_is_bright.unwrap_or(false));
```

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
