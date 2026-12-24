# Replay fixtures

Byte streams for the `jetfish_replay` suite, split into two groups. Upstream
`LICENSE` files are kept in `conformance/{alacritty,vt100,xterm}/`,
`apps/eza/`, `apps/zellij/`, and `apps/zoxide/`.

Regenerate a replay baseline with `UPDATE_SNAPSHOTS=1 cargo test -p jetfish_replay`.

## conformance/

Vendored upstream terminal test corpora.

| Directory | Source |
|---|---|
| `alacritty/` | alacritty `tests/ref` recordings |
| `vt100/` | vt100-rust fixtures |
| `xterm/` | xterm.js escape-sequence tests |

`vt100/data/` and `xterm/` are also driven by `crates/replay/tests/crawl.rs`
and `examples/xterm_fixtures.rs`.

## apps/

One captured session per app, replayed by `crates/replay/tests/{name}.rs`
(or the consolidated `tui_protocol.rs`). A `.snapshot` (or `snapshot.txt`)
pins the cell screen's stable dump next to the raw `*.stdout` / `recording`.

`asciigraph/`, `atuin/`, `bandwhich/`, `bat/`, `bookokrat/`, `bottom/`,
`broot/`, `bubbletea/`, `c-menu/`, `crush/`, `difftastic/`, `divergence/`,
`duf/`, `embedded-graphics-terminal/`, `eza/`, `fancy-cat/`, `fd/`, `fish/`,
`ftxui/`, `fzf/`, `gitui/`, `glamour/`, `glow/`, `goaccess/`, `gum/`,
`herdr/`, `hex/`, `htop/`, `lazygit/`, `mdr/`, `micro/`, `opentui/`, `pi/`,
`ratatui/`, `rich/`, `starship/`, `termbench/`, `textual/`, `vhs/`, `wtf/`,
`yazi/`, `zellij/`, `vtebench/`, `zoxide/`

## langs/

Language/codepoint rendering prompts, driven by `crates/replay/tests/tibetan.rs`.
A `*.stdout` holds a short prompt byte stream; its `.snapshot` pins the cell
screen's stable dump (the packed fallback-font cell model and a reverse-video
selection over the run).
