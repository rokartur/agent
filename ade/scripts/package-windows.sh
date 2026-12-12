#!/bin/sh
# Builds the Windows release asset: a zip of Agent/ade.exe, Agent/VERSION and Agent/ade.sig, the Ed25519 signature of
# VERSION, a NUL and ade.exe, which update.rs checks before it installs. Needs OpenSSL 3 and 7-Zip.
# Usage: package-windows.sh <ade.exe> <version> <private key, PEM> <zip to write, absolute>
set -eu
exe=$1 version=$2 key=$3 zip=$4
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir "$dir/Agent"
cp "$exe" "$dir/Agent/ade.exe"
printf '%s' "$version" > "$dir/Agent/VERSION"
{ printf '%s\0' "$version"; cat "$dir/Agent/ade.exe"; } > "$dir/message"
openssl pkeyutl -sign -rawin -inkey "$key" -in "$dir/message" -out "$dir/Agent/ade.sig"
rm -f "$zip"
(cd "$dir" && 7z a -tzip -mx=9 "$zip" Agent > /dev/null)
