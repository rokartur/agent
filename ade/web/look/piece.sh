#!/bin/bash
# On the MacBook: look/piece.sh <name[,name]> [both|web|gpui]. Runs pieces on the Studio with the app of bench.sh, prints what
# differs and fetches their pictures into look/.out. SCENES=1 runs scenes of scenes.ts instead of pieces,
# MOTION=1 films what moves in the pieces, FILMS=1 in the whole app (films.ts).
cd "$(dirname "$0")/../../.."
tree=$(basename "$PWD") out=ade/web/look/.out
# Two worktrees may run at once: each has its own folder and ports there.
n=$(( $(printf %s "$PWD" | cksum | cut -d' ' -f1) % 300 * 10 + 30000 ))
mkdir -p $out
kind=pieces; [[ -z "${SCENES:-}" ]] || kind=scenes; [[ -z "${MOTION:-}" ]] || kind=motion; [[ -z "${FILMS:-}" ]] || kind=films
area=$(git branch --show-current)
# ADE_RUNS names another folder of the Studio with an app in it, for ADE_KEEP=1.
runs=${ADE_RUNS:-offload.noindex/ade-gpui-runs/${area#t3/ade-gpui-}}
# ADE_KEEP=1 keeps the app of the last run.
if [[ -z "${ADE_KEEP:-}" ]]; then
  ade/web/look/bench.sh wait
  ssh studio "test -e $runs; and mv $runs $runs.old$$; rm -rf $runs.old$$; cp -cR offload.noindex/ade-gpui-runs/trunk-$(cat /tmp/ade-gpui-train/built) $runs" 2> /dev/null || {
    # The Studio refuses a session now and then; the tests would run on the app of the last run.
    echo "the trunk's app was not copied to $runs: run it again"
    exit 1
  }
fi
rsync -a --delete --exclude node_modules --exclude look/.out ade/web/ "studio:$runs/ade/web/" 2> /dev/null
# The page's side runs in the last Tauri commit's own web folder, with this harness laid into it.
reference=$(git rev-parse --path-format=absolute --git-common-dir)/../.agents/worktrees/ade-gpui-reference/ade
page=offload.noindex/ade-gpui-runs/page-$tree
rsync -a --delete --exclude node_modules --exclude target --exclude /web/dist --exclude /web/look --exclude /web/e2e "$reference/" "studio:$page/ade/" 2> /dev/null
rsync -a "$reference/web/e2e/" "studio:$page/ade/web/e2e/" 2> /dev/null
rsync -a --ignore-existing ade/web/e2e/ "studio:$page/ade/web/e2e/" 2> /dev/null
rsync -a --delete ade/web/e2e/gpui/ "studio:$page/ade/web/e2e/gpui/" 2> /dev/null
rsync -a --delete --exclude look/.out ade/web/look "studio:$page/ade/web/" 2> /dev/null
ssh studio bash -s > $out/run.log 2>&1 << REMOTE
ulimit -n 10240; export PATH=\$HOME/.cargo/bin:\$HOME/.bun/bin:/opt/homebrew/bin:\$PATH
export LOOK=$kind LOOK_OUT=/tmp/ade-gpui-look-$tree LOOK_PORT=$n ADE_E2E_PORT=$((n + 1)) LOOK_BOXES=${LOOK_BOXES:-} LOOK_TABS=${LOOK_TABS:-} LOOK_MODAL=${LOOK_MODAL:-} LOOK_ASK=${LOOK_ASK:-} LOOK_PAGE=~/$page/ade/web
cd ~/$runs/ade && web/look/run.sh ${2:-both} $1
REMOTE
code=$?
grep -E "^error|panicked|differ|missing|ended|failed|Error:|^OFF|^ok |moves" -A${ADE_AFTER:-8} $out/run.log | grep -v '^{"ok":true' | cut -c1-220 | head -120
rsync -a --exclude "motion-*-*-*.web.png" --exclude "motion-*-*-*.gpui.png" "studio:/tmp/ade-gpui-look-$tree/" $out/
echo "exit $code; the whole log is $out/run.log"
