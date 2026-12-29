<div align="center">

<img src="assets/logo-dark.svg" alt="jet.fish: A GPU-accelerated terminal emulator" width="168" height="168" />

# jet.fish

**The terminal for the long way home.**

</div>

## What is jet.fish?

**jet.fish** is a GPU-accelerated terminal emulator built with Rust and `wgpu`, organized into four decoupled stages:

- **Event, PTY & Window:** PTY I/O, timers, wake throttling, termios, process control, window management, input events.
- **Protocol I/O:** A `#![forbid(unsafe_code)]`, `no_std`-by-default DEC VT500 parser and input encoder with a zero-allocation hot path and runtime SIMD dispatch across x86, AArch64 NEON, and WebAssembly.
- **Layout and Grid alignment:** Row shaping and wrapping with Unicode width alignment across wide CJK, emoji, and grapheme clusters.
- **Glyph rasterization:** SIMD rasterization directly into paged glyph atlas slots before handing off to `wgpu` for rendering.

## Tech Stack

- [Calloop](https://crates.io/crates/calloop) drives PTY I/O, timers, and wake throttling.
- [Fearless SIMD](https://crates.io/crates/fearless_simd) accelerates `vtty`'s parser and width tables.
- [Glifo](https://crates.io/crates/glifo) owns the glyph atlas: pages, slot packing, and cache keys.
- [ICU4X](https://crates.io/crates/icu_properties) provides the Unicode width and emoji tables for [vtty_width](https://crates.io/crates/vtty_width).
- [Parley](https://crates.io/crates/parley) shapes and wraps each row.
- [rustix](https://crates.io/crates/rustix) provides safe POSIX syscalls for PTY, termios, and process control.
- [Skrifa](https://crates.io/crates/skrifa) reads font metrics, bitmap tables, and variation axes.
- [Vello CPU](https://crates.io/crates/vello_cpu) rasterizes glyphs into Glifo atlas pages.
- [vtty](https://crates.io/crates/vtty) parses the byte stream and encodes keys, mouse reports, and paste.
- [wgpu](https://crates.io/crates/wgpu) composites cells and glyph atlas pages on the GPU.
- [winit](https://crates.io/crates/winit) manages native windows, input, and events across macOS, Wayland, and X11.

## Features

- **VT/xterm emulation:** scroll regions, margins, alt screen, `DEC 2026` synchronized output
- **Inline images:** Sixel, kitty graphics, iTerm2
- **Programming ligatures:** `liga`/`calt`, split at selection and `SGR` boundaries
- **Unicode:** wide CJK, emoji, grapheme clusters (`ICU4X` + `vtty_width`)
- **Themes:** base16 and xterm-256 with a CIELAB-derived 6×6×6 cube
- **Windows, tabs, and splits:** multiple surfaces on one `wgpu` context
- **Shell integration:** `OSC 133` prompt/command markers, `OSC 7` working directory
- **OSC controls:** hyperlinks (`OSC 8`), clipboard (`OSC 52`), notifications (`OSC 9`/`99`/`777`)
- **Input:** kitty keyboard protocol, bracketed paste, mouse tracking, focus reporting

## Configuration

1. Create `~/.config/jetfish` folder

2. Extract `jetfish-themes.tar.gz` into `~/.config/jetfish` (creates `~/.config/jetfish/themes/`)

3. Configure `~/.config/jetfish/config.toml`

```toml
[theme]
name = "Flexoki Light"
bold_is_bright = false

[font]
family = "Lilex Nerd Font Mono"
size = 14.0
ligatures = true
bold_weight = 700.0
emoji_presentation = "emoji"
```

## Download

Prebuilt packages for macOS, Linux (`.deb`, `.rpm`, `.pkg.tar.zst`, `.AppImage`), FreeBSD, and NetBSD (along with `jetfish-themes.tar.gz`) are available on the [GitHub Releases](https://github.com/pindash-io/jet.fish/releases) page.

Verify downloads with `SHA256SUMS.txt` and their matching `.minisig2` file via [Minisign 2](https://github.com/jedisct1/zig-minisign):

```sh
sha256sum -c SHA256SUMS.txt --ignore-missing
minisign -V -P "U0ybHYy7CxGJL9yUzxzZSuCjT+mJ3gg9djujVEh3Dm4slmI3zlATg8GM" -m <file>
```

## Build

```sh
just build    # debug binary
just release  # release binary
just test     # tests
just pack     # package the app
```

Requires Rust and [`just`](https://just.systems).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
