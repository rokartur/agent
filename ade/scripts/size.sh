#!/usr/bin/env bash
# Builds dist/Agent.app, prints its binary and zip size, and fails when the crate count breaks its budget in plans/ade.md.
# Override the limit to test the gate: ADE_MAX_CRATES=400 scripts/size.sh
set -euo pipefail
cd "$(dirname "$0")/.."

# The Tauri release job already built and signed its package. Measure those exact files.
if [ "${1:-}" = --tauri ]; then
    if [ "$#" -ne 3 ]; then
        echo "usage: scripts/size.sh --tauri <archive> <installed directory>" >&2
        exit 2
    fi
    bytes=$(wc -c < "$2")
    kib=$(du -sk "$3" | cut -f1)
    awk -v bytes="$bytes" -v kib="$kib" -v archive="$(basename "$2")" -v installed="$(basename "$3")" 'BEGIN { printf "download_mb %.1f %s\ninstalled_mb %.1f %s\n", bytes / 1048576, archive, kib / 1024, installed }'
    exit
fi

max_crates=${ADE_MAX_CRATES:-540}

# libghostty-vt-sys builds with $ZIG when set; the pinned Ghostty commit needs the Zig named in Cargo.toml.
want_zig=$(sed -n 's/.*builds with Zig \([0-9.]*[0-9]\).*/\1/p' Cargo.toml)
have_zig=$("${ZIG:-zig}" version)
if [ "$have_zig" != "$want_zig" ]; then
    echo "FAIL zig $have_zig, Cargo.toml pins libghostty-vt to Zig $want_zig"
    exit 1
fi

scripts/bundle.sh
rm -f dist/Agent.zip
ditto -c -k --keepParent dist/Agent.app dist/Agent.zip

binary=$(stat -f %z target/release/ade)
zip=$(stat -f %z dist/Agent.zip)
crates=$(cargo tree --locked -e normal,build --prefix none | sed 's/ (\*)$//' | sort -u | wc -l | tr -d ' ')

echo "     binary_mb $(awk -v b="$binary" 'BEGIN { printf "%.2f", b / 1048576 }')"
echo "     zip_mb $(awk -v b="$zip" 'BEGIN { printf "%.2f", b / 1048576 }')"
if [ "$crates" -gt "$max_crates" ]; then
    echo "FAIL crates $crates > $max_crates"
    exit 1
fi
echo "ok   crates $crates <= $max_crates"
