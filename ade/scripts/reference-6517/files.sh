#!/bin/bash
# Exclusively for the opt-in paired run on Studio. A fixture path selects the document matrix.
set -euo pipefail
umask 077
if [[ $# != 5 && $# != 6 ]]; then
  echo "usage: bash files.sh /tmp/ade-RUN-DIR FIRST_PORT NIGHTLY_EXECUTABLE ADE_EXECUTABLE CLI_EXECUTABLE [PINNED_T3_TEST_FIXTURES]" >&2
  exit 2
fi
root="$1"
port="$2"
for executable in "$3" "$4" "$5"; do
  [[ "$executable" == /* && -x "$executable" && -f "$executable" ]] || { echo "An absolute path to each executable is required" >&2; exit 2; }
done
[[ "$root" =~ ^/tmp/ade-[a-zA-Z0-9._-]+(/[a-zA-Z0-9_-]+)*$ && ${#root} -le 47 ]] || { echo "Use a new short /tmp/ade-… directory" >&2; exit 2; }
[[ "$port" =~ ^[1-9][0-9]{3,4}$ && "$port" -ge 1024 && "$port" -le 65468 ]] || { echo "Invalid port" >&2; exit 2; }
if [[ $# == 6 ]]; then
  [[ "$6" == /tmp/ade-* && -d "$6" ]] || { echo "Use a staged copy of the pinned T3 test fixtures" >&2; exit 2; }
fi
tools="$(cd "$(dirname "$0")" && pwd -P)"
web="$(cd "$tools/../../web" && pwd -P)"
node="$(command -v node)"
# Deliberately refuse an existing path, including a symlink.
mkdir "$root"
mkdir "$root"/{home,tmp,repo}
cd "$root/repo"
exec env -i HOME="$root/home" CFFIXED_USER_HOME="$root/home" TMPDIR="$root/tmp/" GIT_CONFIG_NOSYSTEM=1 \
  PATH="/usr/bin:/bin:/usr/sbin:/sbin" LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8 NO_COLOR=1 \
  FILES_RUN="$root" REF_WEB="$web" REF_CDP_PORT="$((port+1))" ADE_E2E_PORT="$((port+2))" \
  NIGHTLY_APP="$3" ADE_APP="$4" ADE_CLI="$5" FILES_DOCUMENTS="${6:-}" \
  "$node" "$web/node_modules/@playwright/test/cli.js" test --config="$tools/files.config.cjs"
