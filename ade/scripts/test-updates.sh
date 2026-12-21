#!/usr/bin/env bash
# T3-159, in isolation: Agent's own updates. Nothing here touches the installed Agent, ~/.agents or GitHub, and no
# real signing key is read: every key is made for one test and goes with it.
#
#   rust    the updates module's tests. One runs the release job's signer, sign-tauri-update.py, against Agent's
#           check: ADE_UPDATES_PYTHON names a Python 3.9 or later for it, python3 by default.
#   signer  sign-tauri-update_test.py: the signer and package-tauri.sh, compared byte for byte with OpenSSL 3 or later,
#           ADE_UPDATES_OPENSSL (Homebrew's, then the one on PATH, by default).
#   web     the unit tests of the pill and About, and oxlint and oxfmt over the update's web files.
#   e2e     e2e/updates.e2e.ts on the built app. It runs a copy of the app in a run folder of its own, with a home and
#           a feed folder per test, so the built app comes out as it went in; this step checks that.
#
# Usage: ade/scripts/test-updates.sh [<built app: Agent.app or the executable>] [playwright filters]
#   ADE_UPDATES_STEPS picks the steps, "rust signer web e2e" by default; only e2e needs the built app.
#   ADE_E2E_PORT moves the DevTools ports (29630 by default; the suite takes it up to +63).
set -euo pipefail
ade=$(cd "$(dirname "$0")/.." && pwd -P)
steps=" ${ADE_UPDATES_STEPS:-rust signer web e2e} "
built=${1:-}
[ $# -eq 0 ] || shift
case $steps in
  *" e2e "*) [ -n "$built" ] || { echo "Usage: test-updates.sh <built Agent.app or executable> [playwright filters]" >&2; exit 2; } ;;
esac
run=$(mktemp -d "${TMPDIR:-/tmp}/ade-t3-6517-updates-run.XXXXXX")
echo "logs in $run"
python=${ADE_UPDATES_PYTHON:-python3}
openssl=${ADE_UPDATES_OPENSSL:-$(command -v /opt/homebrew/bin/openssl || command -v openssl || true)}
failed=0

step() { printf '\n== %s\n' "$*"; }
# check <what it shows> <command>...
check() {
  local what=$1
  shift
  if "$@"; then echo "ok   $what"; else echo "FAIL $what"; failed=1; fi
}
wants() { case $steps in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

if wants rust; then
  step "rust: the updates module, with the release signer run by $python"
  (cd "$ade" && ADE_UPDATES_PYTHON=$python CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2} cargo test -p ade-tauri --locked updates:: 2>&1 | tee "$run/rust.log" | grep -E '^test |test result') || failed=1
fi

if wants signer; then
  step "signer: sign-tauri-update.py and package-tauri.sh, against ${openssl:-no OpenSSL}"
  [ -n "$openssl" ] || { echo "FAIL no OpenSSL 3 or later; set ADE_UPDATES_OPENSSL"; failed=1; }
  # ADE_UPDATES_OPENSSL set makes a missing or old OpenSSL fail the comparisons instead of skipping them.
  (ADE_UPDATES_OPENSSL=$openssl "$python" -I "$ade/scripts/sign-tauri-update_test.py" 2>&1 | tee "$run/signer.log" | tail -4) || failed=1
fi

if wants web; then
  step "web: pill and About"
  (cd "$ade/web" && bunx vitest run src/update-model.test.ts src/update-pill.test.tsx 2>&1 | tee "$run/web.log" | tail -6) || failed=1
  web_files=(src/update-ipc.ts src/update-model.ts src/update-model.test.ts src/update-pill.tsx src/update-pill.test.tsx src/update-settings.tsx e2e/updates.e2e.ts)
  (cd "$ade/web" && bunx oxlint "${web_files[@]}" && bunx oxfmt --check "${web_files[@]}") > "$run/web-lint.log" 2>&1 || failed=1
  tail -4 "$run/web-lint.log"
fi

if wants e2e; then
  step "e2e: e2e/updates.e2e.ts on a copy of $built"
  exe=$built
  if [ -f "$built/Contents/Info.plist" ]; then
    exe=$built/Contents/MacOS/$(plutil -extract CFBundleExecutable raw -o - "$built/Contents/Info.plist")
    app=$built
  elif [ "$(uname -s)" = Darwin ]; then
    app=$(cd "$(dirname "$exe")/../.." && pwd -P)
  else
    app=$(dirname "$exe")
  fi
  [ -f "$exe" ] && [ -x "$exe" ] || { echo "FAIL no executable at $exe" >&2; exit 2; }
  # What says the built app is the one that went in: its binary and the file with its version.
  sum=$(command -v sha256sum || echo "shasum -a 256")
  digest() { for file in "$exe" "$app/Contents/Info.plist" "$app/update-manifest"; do [ ! -f "$file" ] || $sum "$file"; done; }
  beside() { ls -A "$(dirname "$app")"; }
  digest > "$run/before.sha256"
  beside > "$run/before.ls"
  (cd "$ade/web" && ADE_APP=$exe ADE_E2E_PORT=${ADE_E2E_PORT:-29630} bunx playwright test e2e/updates.e2e.ts --reporter=list --output="$run/e2e" "$@" 2>&1 | tee "$run/e2e.log" | grep -E '✓|✘|-  |passed|failed|skipped|flaky') || failed=1
  # shellcheck disable=SC2329 # check runs it
  unchanged() { digest | cmp -s - "$run/before.sha256"; }
  # shellcheck disable=SC2329 # check runs it
  alone() { beside | cmp -s - "$run/before.ls"; }
  check "the built app is as it went in" unchanged
  check "nothing new beside the built app" alone
fi
exit $failed
