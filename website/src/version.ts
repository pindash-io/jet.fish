import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const cargoToml = readFileSync(resolve(process.cwd(), "../Cargo.toml"), "utf8");

const matched = cargoToml.match(
    /\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m,
);

export const version = matched?.[1] ?? "0.1.0";
