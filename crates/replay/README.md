# jetfish_replay

<!-- cargo-rdme start -->

VT conformance and replay: replay a `JETFISH_LOG` file through `vtty` and
draw the reconstructed screen, plus generate synthetic PTY streams and
logs for debugging.

The log format is written by `jetfish_log::log`:

```text
[  1234ms] pty.out eng=1 83 bytes: \x1b[?u\x1b[>0q...
[  1234ms] poll eng=1 data arrived: text_lines=2 cursor=61
[  1234ms] layout eng=1 width=1538 vt=0 glyphs=53 pages=1 text_lines=2
```

The debugging loop this crate enables:
1. `generate::scenarios` / `generate::random_bytes` produce a vt byte
stream (a scenario or fuzz bytes).
2. `chunkify` turns it into timestamped `Chunk`s; `write_log` records
those chunks as a `JETFISH_LOG` file (via
`jetfish_log::escape_bytes`).
3. `parse_log` reads the log back; `replay` feeds it through
`vtty::Parser` into a `jetfish_cell::CellScreen`; `draw`/`draw_colored`
render the result for inspection or diffing.

- `src/`: replay a `JETFISH_LOG` through `vtty` into a `CellScreen`,
generate synthetic streams/logs, and drive a live PTY.
- `tests/`: per-app recorded sessions, the vendored conformance corpora
(`alacritty`, `vt100`, `xterm`), and the consolidated protocol suite.
- `examples/`: debugging probes (resize, prompt position, xterm fixtures).

The fixtures live in `assets/fixtures/{cell,conformance,apps}`; regenerate
a baseline with `UPDATE_SNAPSHOTS=1 cargo test -p jetfish_replay`.
<!-- cargo-rdme end -->

## License

Licensed under either of [Apache-2.0](../../license-apache) or
[MIT](../../license-mit) at your option.
