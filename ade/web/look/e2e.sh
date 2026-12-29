#!/bin/bash
# On this Mac, from any checkout: look/e2e.sh "<e2e files and playwright flags>". Waits for the trunk's app that holds this
# branch's landed commits (bench.sh), then runs the end to end tests of the checkout against it on the Studio. Example:
#   ade/web/look/e2e.sh "/sidebar.e2e -g 'renames a thread'"
# The end of the log is printed; all of it stays in look/.out/e2e.log. ADE_KEEP=1 keeps the app of the
# last run and takes only the tests as they are now. ADE_PACKAGE=1 runs the app from a bundle (scripts/package.sh), which
# the tests of system links, notifications and updates change copies of, with the helper that presses the system's menus.
set -uo pipefail
. "$(dirname "$0")/alive.sh"
top=$(cd "$(dirname "$0")/../../.." && pwd -P)
cd "$top"
log=ade/web/look/.out/${ADE_LOG:-e2e}.log
mkdir -p "$(dirname "$log")"
path='ulimit -n 10240; export PATH=$HOME/.cargo/bin:$HOME/.bun/bin:/opt/homebrew/bin:$PATH'
area=$(git branch --show-current)
# ADE_RUNS names another folder of the Studio with an app in it, for ADE_KEEP=1.
runs=${ADE_RUNS:-offload.noindex/ade-gpui-runs/${area#t3/ade-gpui-}}
if [[ -z "${ADE_KEEP:-}" ]]; then
  ade/web/look/bench.sh wait
  ssh studio "test -e $runs; and mv $runs $runs.old$$; rm -rf $runs.old$$; cp -cR offload.noindex/ade-gpui-runs/trunk-$(cat /tmp/ade-gpui-train/built) $runs" 2> /dev/null || { echo "the app could not be copied on the Studio, run it again"; exit 1; }
fi
rsync -a --delete --exclude node_modules --exclude look/.out --exclude /dist ade/web/ "studio:$runs/ade/web/" 2> /dev/null
# One range of ports for each checkout and log: 62 of them from here.
port=$((20000 + $(cksum <<< "$top${ADE_LOG:-}" | cut -d' ' -f1) % 140 * 64))
# Six suites at once: under more, the tests' own waits run out.
slot=
until [[ -n "$slot" ]]; do
  for n in 1 2 3 4 5 6; do
    if shlock -f "/tmp/ade-gpui-e2e-slot-$n" -p $$; then slot=/tmp/ade-gpui-e2e-slot-$n; break; fi
  done
  [[ -n "$slot" ]] || sleep 1
done
trap 'rm -f "$slot"' EXIT
ssh studio bash -s > "$log" 2>&1 << REMOTE
$path
cd ~/$runs/ade/web || exit 1
[[ -d node_modules/@playwright ]] || bun install --frozen-lockfile --silent
# The page of phones and browsers, which a packaged app has in its Resources.
page=~/offload.noindex/ade-gpui-runs/web-$(git rev-parse HEAD:ade/web/src)
if [[ ! -f \$page/mobile.html ]]; then bunx vite build --logLevel warn --outDir \$page.\$\$ && mv \$page.\$\$ \$page; fi
mkdir -p ../target/Resources && ln -sfn \$page ../target/Resources/web
behind=\$PWD/../target/.e2e-behind.dylib
[[ \$behind -nt ../scripts/e2e-behind.m ]] || clang -dynamiclib -fobjc-arc -framework AppKit ../scripts/e2e-behind.m -o "\$behind"
export ADE_AGENT_CLI=\$PWD/../../cli/target/debug/agent ADE_APP=\$PWD/../target/debug/ade ADE_E2E_PORT=$port ADE_TEST_BEHIND=\$behind
${ADE_SMALL:+export ADE_SMALL=$ADE_SMALL ADE_OVERFLOW=\$PWD/../target/overflow.txt; rm -rf ../target/overflow.txt*}
${ADE_TEST_CYCLES:+export ADE_TEST_CYCLES=$ADE_TEST_CYCLES}
if [[ -n "${ADE_PACKAGE:-}" ]]; then
  [[ -f dist/mobile.html ]] || bun run build > /dev/null || exit 1
  export ADE_APP=\$(cd .. && pwd)/dist/Agent.app/Contents/MacOS/ade-tauri ADE_TEST_NATIVE_MENU=\$PWD/../target/.desktop-native ADE_PROFILE=debug
  [[ \$ADE_APP -nt ../target/debug/ade ]] || (cd .. && scripts/package.sh) || exit 1
  [[ \$ADE_TEST_NATIVE_MENU -nt e2e/desktop-native.swift ]] || swiftc e2e/desktop-native.swift -o "\$ADE_TEST_NATIVE_MENU" || exit 1
fi
bunx playwright test --reporter=list --output=../target/e2e-results/${ADE_LOG:-e2e} $1
REMOTE
status=$?
sed $'s/\x1b\\[[0-9;]*m//g' "$log" | grep -vE "mux_client|^ +(at |[0-9]* \||> [0-9]+ \||\|)|ApplePersistence" | tail -${ADE_TAIL:-120} | cut -c1-240
exit $status
