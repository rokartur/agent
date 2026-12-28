#!/bin/bash
# On the Studio, in ade/web: look/run.sh web|gpui|both [name,name]. A name is a scene of scenes.ts, or with
# LOOK=pieces a component of look/pieces. Pictures land in $LOOK_OUT.
set -euo pipefail
cd "$(dirname "$0")/.."
export ADE_CDP=1 LOOK_OUT=${LOOK_OUT:-/tmp/ade-gpui-look} LOOK_SCENES=${2:-} LOOK_PORT=${LOOK_PORT:-29700}
[[ -n "$LOOK_SCENES" ]] || unset LOOK_SCENES
[[ -d node_modules/@playwright ]] || bun install --frozen-lockfile
export ADE_APP=${ADE_APP:-/Volumes/Kingston/ade-gpui-reference/Agent.app/Contents/MacOS/ade-tauri} ADE_E2E_PORT=${ADE_E2E_PORT:-29710}
# The fake agent the films talk to: the same one behind both apps.
export ADE_FAKE=${ADE_FAKE:-$PWD/../target/debug/ade}
if [[ ${LOOK:-scenes} = motion ]]; then config=look/motion.config.ts gpui=look/motion.ts
elif [[ ${LOOK:-scenes} = films ]]; then config=look/films.config.ts gpui=look/films-gpui.ts
elif [[ ${LOOK:-scenes} = pieces ]]; then config=look/pieces.config.ts gpui=look/pieces.ts; else config=look/look.config.ts gpui=look/gpui.ts; fi
if [[ "$1" != gpui ]]; then (cd "$LOOK_PAGE" && { [[ -d node_modules/@playwright ]] || bun install --frozen-lockfile; } && bunx playwright test --config $config) || [[ $LOOK = motion || $LOOK = films ]]; fi
if [[ "$1" != web ]]; then
  export ADE_TEST_BEHIND=$PWD/../target/.e2e-behind.dylib
  [[ $ADE_TEST_BEHIND -nt ../scripts/e2e-behind.m ]] || clang -dynamiclib -fobjc-arc -framework AppKit ../scripts/e2e-behind.m -o "$ADE_TEST_BEHIND"
  ADE_GPUI=${ADE_GPUI:-$PWD/../target/debug/ade} bun $gpui
fi
