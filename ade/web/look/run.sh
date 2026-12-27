#!/bin/bash
# On the Studio, in ade/web: look/run.sh web|gpui|both [scene,scene]. Pictures land in $LOOK_OUT.
set -euo pipefail
cd "$(dirname "$0")/.."
export LOOK_OUT=${LOOK_OUT:-/tmp/ade-gpui-look} LOOK_SCENES=${2:-}
[[ -n "$LOOK_SCENES" ]] || unset LOOK_SCENES
[[ -d node_modules/@playwright ]] || bun install --frozen-lockfile
export ADE_APP=${ADE_APP:-/Volumes/Kingston/ade-gpui-reference/Agent.app/Contents/MacOS/ade-tauri} ADE_E2E_PORT=${ADE_E2E_PORT:-29710}
if [[ "$1" != gpui ]]; then bunx playwright test --config look/look.config.ts; fi
if [[ "$1" != web ]]; then
  cargo build --manifest-path ../Cargo.toml -p ade --features driver
  ADE_GPUI=${ADE_GPUI:-$PWD/../target/debug/ade} bun look/gpui.ts
fi
