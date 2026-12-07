#!/usr/bin/env bash
# Builds the release binary and fails when it breaks a size budget from plans/ade.md.
# Override a limit to test the gate: ADE_MAX_BINARY_MB=9 scripts/size.sh
set -euo pipefail
cd "$(dirname "$0")/.."

max_binary_mb=${ADE_MAX_BINARY_MB:-14}
max_zip_mb=${ADE_MAX_ZIP_MB:-7}
max_crates=${ADE_MAX_CRATES:-540}

cargo build --release --locked
mkdir -p dist
rm -f dist/ade.zip
# shortcut: zips the bare binary, M8 zips the .app bundle instead.
ditto -c -k target/release/ade dist/ade.zip

binary=$(stat -f %z target/release/ade)
zip=$(stat -f %z dist/ade.zip)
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
