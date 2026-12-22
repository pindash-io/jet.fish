// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Compile the wesl shaders in `shaders/` into WGSL in `OUT_DIR`, where
//! `pipeline.rs` embeds them via `include_str!`.

fn main() {
    for name in ["glyph", "path", "image"] {
        wesl::Compiler::new(wesl::CompileOptions::default())
            .compile(format!("shaders/{name}.wesl"))
            .unwrap_or_else(|e| panic!("WESL {name} shader compilation failed: {e}"))
            .write_artifact(name);
    }
}
