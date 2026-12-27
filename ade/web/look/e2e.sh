#!/bin/bash
# On this Mac, from any checkout: look/e2e.sh "<e2e files and playwright flags>". Builds the app with the driver on the
# Studio in an offload slot, then runs the end to end tests against it there, outside the slots. Example:
#   ade/web/look/e2e.sh "e2e/sidebar.e2e.ts -g 'renames a thread'"
# The end of the log is printed; all of it stays in look/.out/e2e.log. ADE_KEEP=1 skips the build.
set -uo pipefail
top=$(cd "$(dirname "$0")/../../.." && pwd -P)
cd "$top"
log=ade/web/look/.out/${ADE_LOG:-e2e}.log
mkdir -p "$(dirname "$log")"
path='ulimit -n 10240; export PATH=$HOME/.cargo/bin:$HOME/.bun/bin:/opt/homebrew/bin:$PATH'
if [[ -z "${ADE_KEEP:-}" ]]; then
  offload "$path; (cd cli && cargo build --locked -q) && cd ade && cargo build --locked -q -p ade --features driver && cargo build --locked -q -p ade-host --bins && cd web && bun install --frozen-lockfile --silent" > "$log" 2>&1 || {
    grep -E "^error" -A12 "$log" | head -80
    exit 1
  }
fi
mirror=/Volumes/Kingston/offload.noindex/${top#"$HOME/"}
mirror=$(ssh studio "ls -d ~/offload.noindex/${top#"$HOME/"}" 2> /dev/null || echo "$mirror")
# One range of ports for each checkout: 62 of them from here.
port=$((20000 + $(cksum <<< "$top" | cut -d' ' -f1) % 140 * 64))
ssh studio bash -s > "$log" 2>&1 << REMOTE
$path
cd "$mirror/ade/web"
behind=\$PWD/../target/.e2e-behind.dylib
[[ \$behind -nt ../scripts/e2e-behind.m ]] || clang -dynamiclib -fobjc-arc -framework AppKit ../scripts/e2e-behind.m -o "\$behind"
export ADE_AGENT_CLI=\$PWD/../../cli/target/debug/agent ADE_APP=\$PWD/../target/debug/ade ADE_E2E_PORT=$port ADE_TEST_BEHIND=\$behind
bunx playwright test --reporter=list $1
REMOTE
status=$?
sed $'s/\x1b\\[[0-9;]*m//g' "$log" | grep -vE "mux_client|^ +(at |[0-9]* \||> [0-9]+ \||\|)|ApplePersistence" | tail -${ADE_TAIL:-120} | cut -c1-240
exit $status
