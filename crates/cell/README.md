# jetfish_cell

<!-- cargo-rdme start -->

Terminal cell grid and `VT` application.

[`CellScreen`](https://docs.rs/jetfish_cell/latest/jetfish_cell/screen/struct.CellScreen.html) is the `VT` grid, [`CellExtend`](https://docs.rs/jetfish_cell/latest/jetfish_cell/cell_extend/struct.CellExtend.html) the host's extension state.
Rows live in `jetfish_line`, the render side in `jetfish_term`.

Every module is private; the crate exposes one flat surface.

# Control sequences

The erase and edit commands the comments refer to by name:

| Command | Sequence | Meaning |
|---|---|---|
| `EL` | `CSI Ps K` | Erase in line |
| `ED` | `CSI Ps J` | Erase in display |
| `ECH` | `CSI Ps X` | Erase character |
| `DECSEL` | `CSI ? Ps K` | Selective erase in line |
| `DECSED` | `CSI ? Ps J` | Selective erase in display |
| `ICH` | `CSI Ps @` | Insert character |
| `DCH` | `CSI Ps P` | Delete character |
| `IL` | `CSI Ps L` | Insert line |
| `DL` | `CSI Ps M` | Delete line |
| `DECFRA` | `CSI Pt;Pl;Pb;Pr $ x` | Fill rectangle |
| `DECCARA` | `CSI Pt;Pl;Pb;Pr $ r` | Change rectangle attributes |
| `DECRARA` | `CSI Pt;Pl;Pb;Pr $ t` | Reverse rectangle attributes |

# Features

- `kitty` (enabled by default): kitty graphics protocol.
- `iterm2` (enabled by default): iTerm2 inline images.
- `sixel` (enabled by default): `DEC` sixel graphics.
- `simd` (enabled by default): SIMD parser dispatch.
- `hotpath`: per-call hotpath instrumentation.

<!-- cargo-rdme end -->

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

