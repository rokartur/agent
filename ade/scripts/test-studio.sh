#!/bin/bash
# Run from a logged-in Mac desktop. ADE_APP can select a prebuilt bundle. A virtual display this run creates goes away with it.
set -euo pipefail
ade=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$ade/web"
if [[ -z "${ADE_APP:-}" ]]; then
  bun install --frozen-lockfile
  bun run icons
  bun run tauri build --debug --bundles app -- --locked
  target=$(cargo metadata --manifest-path "$ade/Cargo.toml" --no-deps --format-version 1 --locked | jq -er .target_directory)
  product=$(jq -er .productName "$ade/tauri/tauri.conf.json")
  bundle="$target/debug/bundle/macos/$product.app"
  "$ade/scripts/sign-tauri.sh" "$bundle"
  export ADE_APP="$bundle/Contents/MacOS/ade-tauri"
fi
[[ -x "$ADE_APP" && "$ADE_APP" = /* ]] || { echo "ADE_APP must be an absolute executable path" >&2; exit 1; }
display_name=${ADE_TEST_DISPLAY:-ADE Tauri Studio 490}
better=/Applications/BetterDisplay.app/Contents/MacOS/BetterDisplay
# With -j BetterDisplay 5.4 quits at once. It misses a request sent while it starts, which fails after 16 s.
open -g -a BetterDisplay
"$better" get -identifiers > /dev/null 2>&1 || true
display_id() {
  "$better" get "-name=$display_name" -type=VirtualScreen -identifiers | plutil -extract displayID raw -o - -
}
monitor=
created=
cleanup() {
  [[ -z "$monitor" ]] || kill "$monitor" 2>/dev/null || true
  [[ -z "$created" ]] || "$better" discard "-name=$display_name" -type=VirtualScreen
}
trap cleanup EXIT
if ! display=$(display_id 2>/dev/null); then
  created=1
  "$better" create -type=VirtualScreen "-virtualScreenName=$display_name" -useResolutionList=on -resolutionList=1920x1080 -connected=on
  display=$(display_id)
fi
[[ "$display" =~ ^[0-9]+$ ]]
run=$(mktemp -d "/tmp/ade-tauri-490-studio-e2e.XXXXXX")
export ADE_TEST_POSITIONS="$run/positions.log" ADE_E2E_PORT=${ADE_E2E_PORT:-29410}
swiftc "$ade/scripts/e2e-display.swift" -o "$run/positions"
"$run/positions" "$ADE_APP" "$display" --check
echo "Test display $display ($display_name), results in $run"
export ADE_TEST_TRAFFIC_LIGHTS="$run/traffic-lights"
swiftc "$ade/scripts/e2e-traffic-lights.swift" -o "$ADE_TEST_TRAFFIC_LIGHTS"
export ADE_TEST_BEHIND="$run/behind.dylib"
clang -dynamiclib -fobjc-arc -framework AppKit "$ade/scripts/e2e-behind.m" -o "$ADE_TEST_BEHIND"
: > "$ADE_TEST_POSITIONS"
export TMPDIR="$run/tmp"
mkdir "$TMPDIR"
"$run/positions" "$ADE_APP" "$display" "$TMPDIR" > "$ADE_TEST_POSITIONS" &
monitor=$!
caffeinate -di bun run e2e --output="$run/results" "$@" 2>&1 | tee "$run/playwright.log"
