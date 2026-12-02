# jetfish_command

<!-- cargo-rdme start -->

VT command model and its apply contract.

The byte parser decodes into a `Command`, a screen applies it through
`Apply::apply`. The crate owns the parsers, the codec and the
`Commands` buffer.

Every module is private; the crate exposes one flat surface.

- The model: `Command` with `Move`, `Query`, `OscCommand`,
`WindowCommand`, `ColorCommand`, `DefaultColor`, plus `Sgr`,
`Hyperlink`(jetfish_protocol::Hyperlink), and `ShellPrompt`.
- Parsing: `Csi`, `Dcs`, `Esc`, `Osc`, `KittyColorOp`, and the
`Handler`s they dispatch into.
- Applying: `Apply` and the `Commands` buffer.
- Codec: `EncodeSeq` and `DecodeSeq`.
- Replies: `QueryContext`, the report formatters, and
`TERMINAL_NAME`/`TERMINAL_VERSION`.

# Features

The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:

- `kitty` (enabled by default): kitty graphics protocol commands.
- `iterm2` (enabled by default): iTerm2 inline image commands.
<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
