#!/usr/bin/env bash
# Builds the spike's bundle: the Tauri CLI from the same tauri revision as Cargo.toml, unless `cargo-tauri` is on PATH.
set -euo pipefail
cd "$(dirname "$0")"
rev=$(sed -n 's/.*rev = "\([0-9a-f]*\)".*/\1/p' src-tauri/Cargo.toml | head -1)
command -v cargo-tauri >/dev/null || cargo install --locked --git https://github.com/tauri-apps/tauri --rev "$rev" tauri-cli
bun install
[ -f src-tauri/icons/icon.png ] || cargo tauri icon ../Icon/export/macos-default-1024.png -o src-tauri/icons
cargo tauri build "$@"
