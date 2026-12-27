#!/bin/bash
# The one warm tree on the Studio that all branches of the port share. On this Mac, from any checkout of it:
#   bench.sh check            cargo check of the app and its tests
#   bench.sh test "<filter>"  its unit tests, a cargo-nextest filter or names
#   bench.sh app              the app with the driver, kept for e2e.sh, piece.sh and run.sh of this branch
#   bench.sh "<command>"      any other command, in ade/
# It takes the checkout as it is, uncommitted changes and new files too. Jobs run one after another in the order they
# came. The errors are printed; the whole log is look/.out/bench.log of the checkout.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
top=$PWD area=$(git branch --show-current)
area=${area#t3/ade-gpui-}
bench=/Users/artur/Developer/agent/.agents/worktrees/ade-gpui-bench
queue=/tmp/ade-gpui-bench-queue
log=$top/ade/web/look/.out/bench.log
mkdir -p "$queue" "$(dirname "$log")"
case "$1" in
  check) run='cargo check -p ade --all-targets --features driver --message-format short' ;;
  test) run="cargo nextest run -p ade --features driver --no-fail-fast ${2:-}" ;;
  app)
    # What a run needs is cloned, so the next job cannot change it under a running test.
    run='(cd ../cli && cargo build --locked -q) && cargo build -q -p ade --features driver && cargo build -q -p ade-host --bins && {
      runs=$HOME/offload.noindex/ade-gpui-runs/'$area'; rm -rf "$runs"; mkdir -p "$runs/ade/target/debug" "$runs/cli/target/debug"
      (cd .. && for f in $(ls -A | grep -vxE "ade|cli|.git|.agents|target"); do cp -cR "$f" "$runs/"; done
       for f in $(ls -A ade | grep -vx target); do cp -cR "ade/$f" "$runs/ade/"; done
       for f in $(ls -A cli | grep -vx target); do cp -cR "cli/$f" "$runs/cli/"; done
       cp -c cli/target/debug/agent "$runs/cli/target/debug/"
       find ade/target/debug -maxdepth 1 -type f -perm +111 -exec cp -c {} "$runs/ade/target/debug/" \;)
      echo "the app is ready"; }' ;;
  *) run=$1 ;;
esac

ticket=$queue/$(printf '%015d' $(($(date +%s) * 1000 + RANDOM % 1000))).$$
: > "$ticket"
trap 'rm -f "$ticket"' EXIT
while :; do
  for first in "$queue"/*; do
    kill -0 "${first##*.}" 2> /dev/null && break
    rm -f "$first"
  done
  [[ "$first" = "$ticket" ]] && break
  sleep 2
done

git add -A -- . ':!ade/assets/iconly'
state=$(git stash create)
state=${state:-$(git rev-parse HEAD)}
cd "$bench" || exit 1
git clean -fdq -e ade/assets/iconly
git checkout -q --detach -f "$state" || exit 1
offload "ulimit -n 10240; export PATH=\$HOME/.cargo/bin:\$HOME/.bun/bin:/opt/homebrew/bin:\$PATH; cd ade || exit 1; $run" > "$log" 2>&1
status=$?
grep -vE "mux_client|^sending|^Warning: untrusted" "$log" | grep -E "^error|: error|^warning: unused|: warning|panicked|FAIL|Summary|ready|^test result" -A${ADE_AFTER:-0} | sort -u | cut -c1-240 | head -${ADE_TAIL:-120}
echo "exit $status; the whole log is $log"
exit $status
