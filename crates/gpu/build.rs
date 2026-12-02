// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Compile the wesl shaders in `shaders/` into WGSL in `OUT_DIR`, where
//! `pipeline.rs` embeds them via `include_str!`.

fn main() {
    for name in ["glyph", "path", "image"] {
        wesl::Compiler::new(wesl::CompileOptions::default())
            .compile(format!("shaders/{name}.wesl"))
            .inspect_err(|e| eprintln!("{e}"))
            .expect("WESL shader compilation failed")
            .write_artifact(name);
    }
}
