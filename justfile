# jet.fish tasks.

set shell := ["bash", "-c"]

# Build the jetfish terminal binary (dev profile).
build *args:
    cargo build -p jetfish {{args}}

# Build the jetfish terminal binary in release mode.
release *args:
    cargo build --release -p jetfish {{args}}

# Run the workspace test suite.
test *args:
    cargo test {{args}}

# Replay a JETFISH_LOG file; pass replay subcommands (`gen`, `fuzz`, `tail`).
replay *args:
    cargo run -q -p jetfish_replay --bin replay -- {{args}}

# Run the cell and protocol benchmarks.
bench *args:
    cargo bench -p jetfish_cell -p jetfish_protocol {{args}}

# Package the macOS app bundle.
pack *args:
    cargo packager --release -f app {{args}}

# Package the Arch Linux pacman archive (PKGBUILD + .tar.gz).
pack-arch *args:
    cargo packager --release -f pacman {{args}}

# Package the Debian archive (.deb).
pack-deb *args:
    cargo packager --release -f deb {{args}}

# Package the distro-agnostic Linux AppImage.
pack-appimage *args:
    cargo packager --release -f appimage {{args}}
