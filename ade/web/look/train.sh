#!/bin/bash
# Builds the trunk of the port whenever it moved, runs all of its unit tests and keeps what bench.sh wait and e2e.sh take:
# /tmp/ade-gpui-train/{built,tests.log} on this Mac, ~/offload.noindex/ade-gpui-runs/trunk-<commit> on the Studio.
set -uo pipefail
. "$(dirname "$0")/alive.sh"
train=/Users/artur/Developer/agent/.agents/worktrees/ade-gpui-train
out=/tmp/ade-gpui-train
mkdir -p "$out"
cd "$train" || exit 1
while :; do
  tip=$(git rev-parse ade-gpui-trunk)
  if [[ "$tip" = "$(cat "$out/tried" 2> /dev/null)" ]]; then
    sleep 5
    continue
  fi
  echo "$tip" > "$out/tried"
  git clean -fdq -e ade/assets/iconly
  git checkout -q --detach -f "$tip"
  : > "$out/building.log"
  # The app is taken as soon as it stands; the unit tests run on.
  (until grep -q "the app is ready" "$out/building.log"; do sleep 2; done; echo "$tip" > "$out/built") &
  ready=$!
  offload "ulimit -n 10240; export PATH=\$HOME/.cargo/bin:\$HOME/.bun/bin:/opt/homebrew/bin:\$PATH
    (cd cli && cargo build --locked -q) && cd ade && cargo build -q -p ade --features driver && cargo build -q -p ade-agent -p ade-host --bins || exit 1
    runs=\$HOME/offload.noindex/ade-gpui-runs new=\$HOME/offload.noindex/ade-gpui-runs/trunk-$tip
    rm -rf \$new; mkdir -p \$new/ade/target/debug \$new/cli/target/debug
    (cd .. && for f in \$(ls -A | grep -vxE 'ade|cli|.git|.agents|target'); do cp -cR \$f \$new/; done
     for f in \$(ls -A ade | grep -vx target); do cp -cR ade/\$f \$new/ade/; done
     for f in \$(ls -A cli | grep -vx target); do cp -cR cli/\$f \$new/cli/; done
     cp -c cli/target/debug/agent \$new/cli/target/debug/
     find ade/target/debug -maxdepth 1 -type f -perm +111 -exec cp -c {} \$new/ade/target/debug/ \;)
    ls -dt \$runs/trunk-* | tail -n +4 | xargs rm -rf
    echo 'the app is ready'
    cargo nextest run -p ade --features driver --no-fail-fast 2>&1 | cat" > "$out/building.log" 2>&1
  if grep -q "the app is ready" "$out/building.log"; then
    cp "$out/building.log" "$out/tests.log"
    echo "$tip" > "$out/tested"
    echo "$(date +%H:%M) $tip $(grep -a Summary "$out/tests.log" | tail -1)"
  else
    kill $ready 2> /dev/null
    echo "$(date +%H:%M) $tip does not build"
    grep -E "^error" -A8 "$out/building.log" | head -40
  fi
done
