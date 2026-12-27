#!/bin/bash
# All branches of the port meet on `ade-gpui-trunk`, checked and built once for everybody. On this Mac, from any checkout:
#   bench.sh land             merges this branch's commits into the trunk when the two together compile
#   bench.sh wait             waits for the trunk's app and unit tests that hold this branch's landed commits, then prints
#                             the tests that fail; e2e.sh and piece.sh use that app
#   bench.sh check            cargo check of the checkout as it is, uncommitted changes too
#   bench.sh test "<filter>"  its unit tests alone, a cargo-nextest filter or names: slow, only to work on one of them
#   bench.sh "<command>"      any other command, in ade/
# Lands go first, then checks. The errors are printed; the whole log is look/.out/bench.log of the checkout.
set -uo pipefail
. "$(dirname "$0")/alive.sh"
cd "$(git rev-parse --show-toplevel)" || exit 1
top=$PWD area=$(git branch --show-current)
area=${area#t3/ade-gpui-}
trunk=ade-gpui-trunk
bench=/Users/artur/Developer/agent/.agents/worktrees/ade-gpui-bench
queue=/tmp/ade-gpui-bench-queue
log=$top/ade/web/look/.out/bench.log
mkdir -p "$queue" "$queue.done" "$(dirname "$log")"
check='cargo check -p ade --all-targets --features driver --message-format short'

if [[ "$1" = wait ]]; then
  while :; do
    built=$(cat /tmp/ade-gpui-train/built 2> /dev/null)
    [[ -n "$built" ]] && git merge-base --is-ancestor HEAD "$built" && break
    sleep 5
  done
  echo "the trunk's app and tests at ${built:0:8} hold $(git rev-parse --short HEAD)"
  # The unit tests end some minutes after the app is built; these are the last ones that ended.
  echo "unit tests of $(cut -c1-8 /tmp/ade-gpui-train/tested), their output in /tmp/ade-gpui-train/tests.log:"
  grep -aE "^ +(FAIL|SIGABRT|TIMEOUT)|Summary" /tmp/ade-gpui-train/tests.log | sort -u
  exit
fi

case "$1" in
  land)
    level=0
    if [[ -n "$(git status --porcelain -- . ':!ade/assets/iconly')" ]]; then
      echo "commit first: only commits land"
      exit 1
    fi
    state=$(git rev-parse HEAD) ;;
  check) level=1 run=$check ;;
  test) level=2 run="set -o pipefail; cargo nextest run -p ade --features driver --no-fail-fast ${2:-} 2>&1 | cat" ;;
  *) level=2 run=$* ;;
esac
if [[ $level != 0 ]]; then
  git add -A -- . ':!ade/assets/iconly'
  state=$(git stash create)
  state=${state:-$(git rev-parse HEAD)}
fi

name=$level-$(printf '%015d' $(($(date +%s) * 1000 + RANDOM % 1000))).$$
ticket=$queue/$name
echo "$state $area" > "$ticket"
trap 'rm -f "$ticket" "$queue.done/$name"' EXIT
while :; do
  if [[ -f "$queue.done/$name" ]]; then
    cat "$queue.done/$name"
    exit 0
  fi
  for first in "$queue"/*; do
    kill -0 "${first##*.}" 2> /dev/null && break
    rm -f "$first"
  done
  # Who runs keeps its place until it is done, also when a land comes after it.
  running=$(cat "$queue.running" 2> /dev/null)
  if [[ "$first" = "$ticket" ]] && ! { [[ -n "$running" ]] && kill -0 "$running" 2> /dev/null; }; then
    shlock -f "$queue.running" -p $$ && break
  fi
  sleep 1
done
trap 'rm -f "$ticket" "$queue.done/$name" "$queue.running"' EXIT

cd "$bench" || exit 1
git clean -fdq -e ade/assets/iconly
studio() {
  offload "ulimit -n 10240; export PATH=\$HOME/.cargo/bin:\$HOME/.bun/bin:/opt/homebrew/bin:\$PATH; cd ade || exit 1; $1" > "$log" 2>&1
}
report() {
  grep -vE "mux_client|^sending|^Warning: untrusted" "$log" | grep -E "^error|: error|: warning|panicked|FAIL|Summary|^test result" | sort -u | cut -c1-240 | head -${ADE_TAIL:-120}
}

if [[ $level != 0 ]]; then
  git checkout -q --detach -f "$state" || exit 1
  studio "$run"
  status=$?
  report
  echo "exit $status; the whole log is $log"
  exit $status
fi

# Every land that waits comes along; one that breaks the others is left for a turn of its own.
base=$(git rev-parse "$trunk")
others=$(for other in "$queue"/0-*; do [[ "$other" = "$ticket" ]] || echo "${other##*/} $(cat "$other" 2> /dev/null)"; done)
for try in 1 2 3; do
  git checkout -q --detach -f "$base"
  if ! git merge -q --no-edit -m "Merge $area into the port's trunk" "$state" > /dev/null 2>&1; then
    git diff --name-only --diff-filter=U
    git merge --abort
    echo "conflicts with $trunk: merge it into your branch, then land again"
    exit 1
  fi
  along=
  while read -r other_name other_state other_area; do
    [[ -n "$other_state" ]] || continue
    if git merge -q --no-edit -m "Merge $other_area into the port's trunk" "$other_state" > /dev/null 2>&1; then
      along+="$other_name $other_state $other_area"$'\n'
    else
      git merge --abort
    fi
  done <<< "$others"
  if [[ "$(git rev-parse 'HEAD^{tree}')" = "$(git rev-parse "$base^{tree}")" ]] || studio "$check"; then
    landed=$(git rev-parse HEAD)
    if [[ "$(git rev-parse "$trunk")" != "$base" ]]; then
      git merge -q --no-edit "$trunk" > /dev/null && landed=$(git rev-parse HEAD)
    fi
    git branch -f "$trunk" "$landed"
    report
    echo "landed on $trunk as ${landed:0:8}"
    while read -r other_name other_state other_area; do
      [[ -n "$other_name" ]] && echo "landed on $trunk as ${landed:0:8} together with $area" > "$queue.done/$other_name"
    done <<< "$along"
    exit 0
  fi
  # Without the ones that changed a file with an error; when none is left, this branch alone.
  wrong=$(grep -E ": error" "$log" | sed -E 's/:.*//' | sort -u)
  others=$([[ $try = 1 ]] && while read -r other_name other_state other_area; do
    [[ -n "$other_name" ]] || continue
    git diff --name-only "$base...$other_state" | grep -qF "$wrong" || echo "$other_name $other_state $other_area"
  done <<< "$along")
  [[ -n "$along" ]] || break
done
report
echo "not landed: it does not compile with $trunk; the whole log is $log"
exit 1
