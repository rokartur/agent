#!/bin/bash
# On the Studio: ADE_APP=/path/to/Agent.app/Contents/MacOS/ade-tauri ./scripts/test-studio.sh
set -euo pipefail
ade=$(cd "$(dirname "$0")/.." && pwd -P)
: "${ADE_APP:?Set ADE_APP to the built ADE executable}"
[[ -x "$ADE_APP" && "$ADE_APP" = /* ]] || { echo "ADE_APP must be an absolute executable path" >&2; exit 1; }
display_name=${ADE_TEST_DISPLAY:-ADE Tauri Studio 490}
better=/Applications/BetterDisplay.app/Contents/MacOS/BetterDisplay
open -gj -a BetterDisplay
display_id() {
  "$better" get "-name=$display_name" -type=VirtualScreen -identifiers | plutil -extract displayID raw -o - -
}
if ! display=$(display_id 2>/dev/null); then
  "$better" create -type=VirtualScreen "-virtualScreenName=$display_name" -useResolutionList=on -resolutionList=1920x1080 -connected=on
  display=$(display_id)
fi
[[ "$display" =~ ^[0-9]+$ ]]
run=$(mktemp -d "/tmp/ade-tauri-490-studio-e2e.XXXXXX")
export ADE_TEST_POSITIONS="$run/positions.log" ADE_E2E_PORT=${ADE_E2E_PORT:-29410}
echo "Test display $display ($display_name), results in $run"
swiftc "$ade/scripts/e2e-display.swift" -o "$run/positions"
: > "$ADE_TEST_POSITIONS"
"$run/positions" "$ADE_APP" "$display" > "$ADE_TEST_POSITIONS" &
monitor=$!
trap 'kill "$monitor" 2>/dev/null || true' EXIT
cd "$ade/web"
caffeinate -di bun run e2e --output="$run/results" "$@" 2>&1 | tee "$run/playwright.log"
