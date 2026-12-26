#!/usr/bin/env bash
# Prints the download and installed size of a package, the numbers ADR 0008 tracks.
set -euo pipefail

if [ "$#" -ne 2 ]; then
    echo "usage: scripts/size.sh <archive> <installed directory>" >&2
    exit 2
fi
bytes=$(wc -c < "$1")
kib=$(du -sk "$2" | cut -f1)
awk -v bytes="$bytes" -v kib="$kib" -v archive="$(basename "$1")" -v installed="$(basename "$2")" 'BEGIN { printf "download_mb %.1f %s\ninstalled_mb %.1f %s\n", bytes / 1048576, archive, kib / 1024, installed }'
