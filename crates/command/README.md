# jetfish_command

<!-- cargo-rdme start -->

The command model and its apply contract: the byte parser decodes into a
[`Command`](https://docs.rs/jetfish_command/latest/jetfish_command/enum.Command.html), a screen applies it through
[`Apply::apply`](https://docs.rs/jetfish_command/latest/jetfish_command/trait.Apply.html#tymethod.apply). The crate owns the
parsers, the codec and the
[`Commands`](https://docs.rs/jetfish_command/latest/jetfish_command/struct.Commands.html) buffer.

Every module is private; the crate exposes one flat surface.

- The model: `Command` with `Move`, `Query`, `OscCommand`, `WindowCommand`,
  `ColorCommand`, `DefaultColor`, plus `Sgr`, `Hyperlink`, and `ShellPrompt`.
- Parsing: `Csi`, `Dcs`, `Esc`, `Osc`, `KittyColorOp`, and the `Handler`s
  they dispatch into.
- Applying: `Apply` and the `Commands` buffer.
- Codec: `EncodeSeq` and `DecodeSeq`.
- Replies: `QueryContext`, the report formatters, and `TERMINAL_NAME` /
  `TERMINAL_VERSION`.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or
  <https://www.apache.org/licenses/license-2.0>)
- MIT license ([LICENSE-MIT](../../LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
