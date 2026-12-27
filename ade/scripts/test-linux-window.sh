#!/usr/bin/env bash
# Host side of the Linux window tests: runs one stage in an unprivileged container on the Docker engine of the machine it runs
# on (the Mac Studio, context kiri), with the packaged app and Playwright's CDP client mounted. The container is the one
# plans/ade-t3-evidence/linux.md describes: uid 1000, no capabilities, no-new-privileges, no --privileged, Docker's default
# seccomp profile plus the three syscalls Chromium's user-namespace sandbox needs, the network off. It mounts only the
# package, the tools home, the scripts and the result directory. Nothing is published, signed or uploaded.
#
# Usage: test-linux-window.sh <stage> [arguments]
#   keyboard <wm> [scenarios]   test-linux-window-keyboard.mjs: keys through XTEST under the window manager (none openbox fluxbox
#                               icewm xfwm4 metacity i3); exit status 0 when every scenario passed
#   idle [wm]                   test-linux-window-idle.mjs: CPU of the idle app, 60 s after a 20 s settle; 0 when within 2.4 s
#   latency [wm]                test-linux-window-latency.mjs: key to page latency and frame intervals
#   clock [wm] [rounds]         test-linux-window-clock.mjs: the X clock of focus requests, with a stand-in window instead of the app
#   sh <command...>             a command in the same container, with Xvfb running (xvfb-run); for experiments
# Environment:
#   ADE_LW_PACKAGE  directory that holds ADE/ade-tauri (an extracted package)                                (required)
#   ADE_LW_HOME     directory used as the container's home; its ade-tools/ holds node_modules with Playwright (required)
#   ADE_LW_OUT      where results land (default ./lw-out)         ADE_LW_NAME  run name in container names (default lw)
#   ADE_LW_IMAGE    tools image (default ade-t3-6517-linux-win-tools:arm64)
#   ADE_LW_SECCOMP  seccomp profile file (default ./seccomp-userns-v2.json next to this script's work directory)
#   ADE_LW_PLATFORM linux/arm64 (default) or linux/amd64      ADE_LW_CPUS (2)   ADE_LW_MEM (8g)
#   ADE_LW_EXTRA    extra environment for the stage as "NAME=value NAME=value" (ADE_LW_SPY=1, ADE_IDLE_WINDOW=30, ...)
#   ADE_LW_PRELOAD  a directory of scripts to put beside the tests in the container (default: this script's directory)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"   # a non-interactive ssh shell has neither
stage=${1:?stage: keyboard | idle | latency | clock | sh}
shift || true
pkg=${ADE_LW_PACKAGE:?ADE_LW_PACKAGE: a directory that holds ADE/ade-tauri}
home=${ADE_LW_HOME:?ADE_LW_HOME: a directory for the container home, with ade-tools/node_modules}
out=${ADE_LW_OUT:-$PWD/lw-out}
name=ade-t3-6517-linux-${ADE_LW_NAME:-lw}-$stage-$$
image=${ADE_LW_IMAGE:-ade-t3-6517-linux-win-tools:arm64}
seccomp=${ADE_LW_SECCOMP:-$PWD/seccomp-userns-v2.json}
platform=${ADE_LW_PLATFORM:-linux/arm64}
cpus=${ADE_LW_CPUS:-2}
mem=${ADE_LW_MEM:-8g}
d() { docker --context kiri "$@"; }
[ -x "$pkg/ADE/ade-tauri" ] || { echo "no $pkg/ADE/ade-tauri" >&2; exit 2; }
[ -d "$home/ade-tools/node_modules" ] || { echo "no $home/ade-tools/node_modules: run the tools stage of ade-t3-6517-linux.sh first" >&2; exit 2; }
[ -s "$seccomp" ] || { echo "no seccomp profile $seccomp" >&2; exit 2; }
mkdir -p "$out" "$home/ade-tools/lw"
cp "${ADE_LW_PRELOAD:-$here}"/test-linux-window* "$home/ade-tools/lw/"

extra=()
for kv in ${ADE_LW_EXTRA:-}; do extra+=(-e "$kv"); done
case $stage in
  keyboard) cmd="node /home/ubuntu/ade-tools/lw/test-linux-window-keyboard.mjs $*" ;;
  idle) cmd="node /home/ubuntu/ade-tools/lw/test-linux-window-idle.mjs $*" ;;
  latency) cmd="node /home/ubuntu/ade-tools/lw/test-linux-window-latency.mjs $*" ;;
  clock) cmd="node /home/ubuntu/ade-tools/lw/test-linux-window-clock.mjs $*" ;;
  sh) cmd="$*" ;;
  *) echo "unknown stage $stage" >&2; exit 2 ;;
esac

d rm -f "$name" >/dev/null 2>&1 || true
trap 'd rm -f "$name" >/dev/null 2>&1 || true' EXIT
set +e
d run --init --name "$name" --platform "$platform" --network none --user ubuntu \
  --cpus "$cpus" --memory "$mem" --memory-swap "$mem" --pids-limit 4096 --shm-size 1g \
  --cap-drop ALL --security-opt no-new-privileges --security-opt "seccomp=$seccomp" \
  -e HOME=/home/ubuntu -e ADE_APP=/work/pkg/ADE/ade-tauri -e ADE_LW_OUT=/out -e "ADE_LW_CMD=$cmd" ${extra[@]+"${extra[@]}"} \
  -v "$home:/home/ubuntu" -v "$pkg:/work/pkg" -v "$out:/out" \
  "$image" bash -c 'export PATH=/opt/node/bin:/opt/bun:$PATH; cd /home/ubuntu/ade-tools/lw && exec xvfb-run -a -s "-screen 0 1280x800x24" bash -c "$ADE_LW_CMD"'
rc=$?
d inspect "$name" --format 'exit {{.State.ExitCode}} oom-killed={{.State.OOMKilled}} privileged={{.HostConfig.Privileged}} capdrop={{.HostConfig.CapDrop}} network={{.HostConfig.NetworkMode}}' 2>/dev/null >&2 || true
exit "$rc"
