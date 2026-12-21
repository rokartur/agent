#!/usr/bin/env bash
# Runs one stage of test-linux-window.sh for every (mode, window manager) pair, one container after the other, and writes a line for
# each to $ADE_LW_OUT/summary.txt; the results of a pair land in $ADE_LW_OUT/<mode>-<wm>/. test-linux-window-table.py turns them into
# the tables of plans/ade-t3-evidence/linux-window.md.
#
# Usage: test-linux-window-matrix.sh "<modes>" "<window managers>" [stage (keyboard)] [stage arguments...]
# Modes:
#   fix     the package built with the module (ADE_LW_PKG_FIX), the module on
#   off     the same package with ADE_LINUX_WINDOW=off: the module does nothing, so this is the app as the runtime ships it
#   base    a package built without the module (ADE_LW_PKG_BASE), the app as it is in the tree
#   keeper  base, with the C prototype of the focus keeper (test-linux-window-keeper.c) beside it: the experiment that came first
# Environment: ADE_LW_OUT (required)  ADE_LW_HOME  ADE_LW_SECCOMP  ADE_LW_NAME (as test-linux-window.sh)
#              ADE_LW_PKG_FIX  ADE_LW_PKG_BASE  ADE_LW_EXTRA_ALL (more "NAME=value" for every run)
set -u
here=$(cd "$(dirname "$0")" && pwd)
export PATH="$HOME/.bun/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
modes=${1:?modes}
wms=${2:?window managers}
stage=${3:-keyboard}
shift $(($# > 3 ? 3 : $#))
out=${ADE_LW_OUT:?ADE_LW_OUT}
mkdir -p "$out"
for mode in $modes; do
  case $mode in
    fix) pkg=${ADE_LW_PKG_FIX:?ADE_LW_PKG_FIX} extra="" ;;
    off) pkg=${ADE_LW_PKG_FIX:?ADE_LW_PKG_FIX} extra="ADE_LINUX_WINDOW=off ADE_LW_TAG=off" ;;
    base) pkg=${ADE_LW_PKG_BASE:?ADE_LW_PKG_BASE} extra="ADE_LW_TAG=base" ;;
    keeper) pkg=${ADE_LW_PKG_BASE:?ADE_LW_PKG_BASE} extra="ADE_LW_KEEPER=1 ADE_LW_TAG=keeper" ;;
    *) echo "unknown mode $mode" >&2; exit 2 ;;
  esac
  [ "$mode" = fix ] && extra="ADE_LW_TAG=fix"
  [ "$stage" = keyboard ] && extra="$extra ADE_LW_SPY=1"
  for wm in $wms; do
    dir="$out/$mode-$wm"
    rm -rf "$dir" && mkdir -p "$dir"
    started=$(date +%s)
    ADE_LW_PACKAGE="$pkg" ADE_LW_OUT="$dir" ADE_LW_EXTRA="$extra ${ADE_LW_EXTRA_ALL:-}" bash "$here/test-linux-window.sh" "$stage" "$wm" "$@" >"$dir/run.out" 2>&1
    rc=$?
    echo "$(date +%T) stage=$stage mode=$mode wm=$wm rc=$rc secs=$(($(date +%s) - started))" >>"$out/summary.txt"
  done
done
echo "$(date +%T) done" >>"$out/summary.txt"
