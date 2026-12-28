# jetfish_command

<!-- cargo-rdme start -->

`VT` command model and its apply contract.

Byte parser decodes into a [`Command`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.Command.html), and a screen applies it through
[`Apply::apply`](https://docs.rs/jetfish_command/latest/jetfish_command/commands/apply/trait.Apply.html#tymethod.apply). The crate owns the parsers, the codec and the [`Commands`](https://docs.rs/jetfish_command/latest/jetfish_command/commands/struct.Commands.html)
buffer.

Every module is private. The crate exposes one flat surface.

- [`Command`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.Command.html) models a decoded sequence, with [`Move`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.Move.html), [`Query`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.Query.html),
  [`OscCommand`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.OscCommand.html), [`WindowCommand`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.WindowCommand.html), [`ColorCommand`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.ColorCommand.html) and [`DefaultColor`](https://docs.rs/jetfish_command/latest/jetfish_command/command/types/enum.DefaultColor.html)
  grouping the families, plus [`Sgr`](https://docs.rs/vtty_core/latest/vtty_core/style/struct.Sgr.html),
  [`Hyperlink`](https://docs.rs/jetfish_protocol/latest/jetfish_protocol/hyperlink/struct.Hyperlink.html) and [`ShellPrompt`](https://docs.rs/jetfish_command/latest/jetfish_command/command/shell_prompt/struct.ShellPrompt.html).
- [`Csi`](https://docs.rs/jetfish_command/latest/jetfish_command/command/csi/struct.Csi.html), [`Dcs`](https://docs.rs/jetfish_command/latest/jetfish_command/command/dcs/struct.Dcs.html), [`Esc`](https://docs.rs/jetfish_command/latest/jetfish_command/command/esc/struct.Esc.html), [`Osc`](https://docs.rs/jetfish_command/latest/jetfish_command/command/osc/struct.Osc.html) and [`KittyColorOp`](https://docs.rs/jetfish_command/latest/jetfish_command/command/kitty_color/enum.KittyColorOp.html) parse the wire
  form, dispatching through their [`Handler`](https://docs.rs/jetfish_command/latest/jetfish_command/command/dispatch/trait.Handler.html)s.
- [`Apply`](https://docs.rs/jetfish_command/latest/jetfish_command/commands/apply/trait.Apply.html) and the [`Commands`](https://docs.rs/jetfish_command/latest/jetfish_command/commands/struct.Commands.html) buffer hand a decoded command to a screen.
- [`EncodeSeq`](https://docs.rs/jetfish_command/latest/jetfish_command/command/codec/trait.EncodeSeq.html) and [`DecodeSeq`](https://docs.rs/jetfish_command/latest/jetfish_command/command/codec/trait.DecodeSeq.html) round-trip it back to bytes.
- [`QueryContext`](https://docs.rs/jetfish_command/latest/jetfish_command/query/struct.QueryContext.html) and the report formatters answer a query, using the
  caller-supplied terminal name and version for the `XTVERSION` reply.

# Examples

[`Commands`](https://docs.rs/jetfish_command/latest/jetfish_command/commands/struct.Commands.html) buffers decoded commands for batch application:

```rust
use jetfish_command::Commands;

let mut commands = Commands::new();
assert!(commands.is_empty());
assert_eq!(commands.len(), 0);
commands.clear();
```

# Control sequences

The commands the docs refer to by name:

| Command | Sequence | Meaning |
|---|---|---|
| `ED` | `CSI Ps J` | Erase display |
| `EL` | `CSI Ps K` | Erase line |
| `ECH` | `CSI Ps X` | Erase character |
| `DECSED` | `CSI ? Ps J` | Selective erase display |
| `DECSEL` | `CSI ? Ps K` | Selective erase line |
| `DECSECH` | `CSI ? Ps X` | Selective erase character |
| `ICH` | `CSI Ps @` | Insert character |
| `DCH` | `CSI Ps P` | Delete character |
| `IL` | `CSI Ps L` | Insert line |
| `DL` | `CSI Ps M` | Delete line |
| `REP` | `CSI Ps b` | Repeat the last graphic char |
| `SU` | `CSI Ps S` | Scroll up |
| `SD` | `CSI Ps T` | Scroll down |
| `RI` | `ESC M` | Reverse index |
| `SR` | `CSI Ps sp A` | Scroll right |
| `SL` | `CSI Ps sp @` | Scroll left |
| `CHT` | `CSI Ps I` | Cursor forward tab |
| `CBT` | `CSI Ps Z` | Cursor backward tab |
| `HTS` | `CSI H` | Set a tab stop |
| `TBC` | `CSI Ps g` | Clear a tab stop |
| `DECFRA` | `CSI Pt;Pl;Pb;Pr $ x` | Fill rectangle |
| `DECCARA` | `CSI Pt;Pl;Pb;Pr $ r` | Change rectangle attributes |
| `DECRARA` | `CSI Pt;Pl;Pb;Pr $ t` | Reverse rectangle attributes |
| `DECERA` | `CSI Pt;Pl;Pb;Pr $ z` | Erase rectangle |
| `DECSC` | `ESC 7` | Save cursor |
| `DECRC` | `ESC 8` | Restore cursor |
| `DECSCA` | `CSI Ps " q` | Selective erase attribute |
| `DECSTBM` | `CSI Ps;Ps r` | Set scroll region |
| `DECSLRM` | `CSI Pl;Pr s` | Set left/right margins |
| `DECALN` | `ESC # 8` | Alignment test |
| `RIS` | `ESC c` | Full reset |
| `DECSTR` | `CSI ! p` | Soft reset |

# Features

- `iterm2`, enabled by default, iTerm2 inline image commands.
- `kitty`, enabled by default, kitty graphics protocol commands.
- `std`, enabled by default, the host-bound surface (`OSC 7` paths and
  terminal-query OS name).

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
