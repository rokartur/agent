#!/bin/bash
# ADE's half of the transcript comparison, on Studio only (plans/ade-t3-evidence/transcript-comparison.md):
#   bash ade-transcript.sh /tmp/ade-t3-6517-chatvis-RUN FIRST_PORT ADE_EXECUTABLE [long,stream,deny,error]
# A new run directory holds the homes, the workspace, the agent's logs, ADE's shots and the comparison with the T3
# Code 6517 reference shots, which are only read (REF_SHOTS of the reference is never written). One app at a time.
set -euo pipefail
umask 077
if [[ $# -lt 3 || $# -gt 4 ]]; then
  echo "usage: bash ade-transcript.sh /tmp/ade-t3-6517-chatvis-RUN FIRST_PORT ADE_EXECUTABLE [STATES]" >&2
  exit 2
fi
root="$1"
port="$2"
app="$3"
states="${4:-long,stream,deny,error}"
reference="${ADE_TRANSCRIPT_REFERENCE:-/tmp/ade-t3-6517.S7fUck/reference-data/shots}"
[[ "$app" == /* && -x "$app" && -f "$app" ]] || { echo "An absolute path to ADE's executable is required" >&2; exit 2; }
[[ "$root" =~ ^/tmp/ade-t3-6517-chatvis-[a-zA-Z0-9._-]+(/[a-zA-Z0-9_-]+)*$ && ${#root} -le 47 ]] ||
  { echo "Use a new short /tmp/ade-t3-6517-chatvis-… directory" >&2; exit 2; }
[[ "$port" =~ ^[1-9][0-9]{3,4}$ && "$port" -ge 1024 && "$port" -le 65400 ]] || { echo "Invalid port" >&2; exit 2; }
[[ "$states" =~ ^(long|stream|deny|error)(,(long|stream|deny|error))*$ ]] || { echo "Unknown state in $states" >&2; exit 2; }
[[ -d "$reference" ]] || { echo "No reference shots in $reference" >&2; exit 2; }
tools="$(cd "$(dirname "$0")" && pwd -P)"
web="$(cd "$tools/../../web" && pwd -P)"
node="$(command -v node)"
# Deliberately refuse an existing path, including a symlink.
mkdir "$root"
mkdir "$root"/{tmp,adeshots,logs}
shasum -a 256 "$app" > "$root/app-sha256"
cd "$root"
status=0
env -i HOME="$root" CFFIXED_USER_HOME="$root" TMPDIR="$root/tmp/" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null \
  PATH="/usr/bin:/bin:/usr/sbin:/sbin" LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8 NO_COLOR=1 TZ="${TZ:-Europe/Warsaw}" \
  ADE_TRANSCRIPT_RUN="$root" ADE_TRANSCRIPT_STATES="$states" ADE_TRANSCRIPT_PORT="$((port + 2))" \
  ADE_E2E_PORT="$port" ADE_APP="$app" REF_WEB="$web" REF_SHOTS="$root/adeshots" REF_CDP_PORT="$((port + 1))" \
  "$node" "$web/node_modules/@playwright/test/cli.js" test --config="$tools/ade-transcript.config.cjs" || status=$?
"$node" "$tools/ade-transcript.compare.cjs" "$root" "$reference" "$web" || status=$((status ? status : 1))
exit "$status"
