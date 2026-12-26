# jet.fish tasks.

set shell := ["bash", "-c"]

# Build
build *args:
    cargo build -p jetfish {{args}}

release *args:
    cargo build --release -p jetfish {{args}}

# Check
fmt:
    cargo fmt --all --check
    taplo fmt --check --diff

typos:
    typos

rdme *args:
    for crate in crates/*; do cargo rdme --manifest-path "$crate/Cargo.toml" {{args}}; done

clippy *args:
    cargo hack clippy --workspace --locked --optional-deps --each-feature --ignore-unknown-features --features std {{args}} -- -D warnings

check *args:
    cargo hack check --workspace {{args}}

doc:
    RUSTDOCFLAGS='-D warnings' cargo doc --workspace --locked --all-features --no-deps --document-private-items

# Test
test *args:
    cargo test {{args}}

nextest *args:
    cargo nextest run --workspace --locked --all-features --no-fail-fast {{args}}

doc-test *args:
    cargo test --doc --workspace --locked --all-features --no-fail-fast {{args}}

# Tools
replay *args:
    cargo run -q -p jetfish_replay --bin replay -- {{args}}

bench *args:
    cargo bench -p jetfish_cell -p jetfish_protocol {{args}}

version := `cargo pkgid -p jetfish | cut -d@ -f2`

# Package (format: app, appimage, deb, pacman)
pack format='app' *args:
    cargo packager --release -f {{format}} -c '{"version":"{{version}}"}' {{args}}
