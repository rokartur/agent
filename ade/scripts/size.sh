#!/usr/bin/env bash
# Builds dist/Agent.app and fails when it breaks a size budget from plans/ade.md.
# Override a limit to test the gate: ADE_MAX_BINARY_MB=9 scripts/size.sh
set -euo pipefail
cd "$(dirname "$0")/.."

max_binary_mb=${ADE_MAX_BINARY_MB:-14}
max_zip_mb=${ADE_MAX_ZIP_MB:-8}
max_crates=${ADE_MAX_CRATES:-540}

scripts/bundle.sh
rm -f dist/Agent.zip
ditto -c -k --keepParent dist/Agent.app dist/Agent.zip

binary=$(stat -f %z target/release/ade)
zip=$(stat -f %z dist/Agent.zip)
crates=$(cargo tree --locked -e normal,build --prefix none | sed 's/ (\*)$//' | sort -u | wc -l | tr -d ' ')

failed=0
check() {
    local name=$1 value=$2 limit=$3
    if awk -v v="$value" -v l="$limit" 'BEGIN { exit !(v > l) }'; then
        echo "FAIL $name $value > $limit"
        failed=1
    else
        echo "ok   $name $value <= $limit"
    fi
}
check binary_mb "$(awk -v b="$binary" 'BEGIN { printf "%.2f", b / 1048576 }')" "$max_binary_mb"
check zip_mb "$(awk -v b="$zip" 'BEGIN { printf "%.2f", b / 1048576 }')" "$max_zip_mb"
check crates "$crates" "$max_crates"
exit $failed
