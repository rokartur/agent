#!/bin/bash
# On the MacBook: look/piece.sh <name[,name]> [both|web|gpui]. Runs pieces on the Studio through offload, prints what
# differs and fetches their pictures into look/.out. SCENES=1 runs scenes of scenes.ts instead of pieces.
cd "$(dirname "$0")/../../.."
tree=$(basename "$PWD") out=ade/web/look/.out
# Two worktrees may run at once: each has its own folder and ports there.
n=$(( $(printf %s "$PWD" | cksum | cut -d' ' -f1) % 300 * 10 + 30000 ))
mkdir -p $out
kind=pieces; [[ -z "${SCENES:-}" ]] || kind=scenes
offload "ulimit -n 10240; export PATH=\$HOME/.cargo/bin:\$HOME/.bun/bin:/opt/homebrew/bin:\$PATH
export LOOK=$kind LOOK_OUT=/tmp/ade-gpui-look-$tree LOOK_PORT=$n ADE_E2E_PORT=$((n + 1))
cd ade && web/look/run.sh ${2:-both} $1" > $out/run.log 2>&1
code=$?
grep -E "^error|panicked|differ|missing|ended|failed|Error:" -A8 $out/run.log | grep -v '^{"ok":true' | cut -c1-220 | head -120
rsync -a "studio:/tmp/ade-gpui-look-$tree/" $out/
echo "exit $code; the whole log is $out/run.log"
