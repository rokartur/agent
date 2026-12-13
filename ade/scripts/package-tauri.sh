#!/usr/bin/env bash
# Packages the Tauri app from `bun run tauri build` (`--bundles app` on macOS, `--no-bundle` elsewhere) into dist/tauri:
# macOS ADE.app signed by sign-tauri.sh and zipped; Windows and Linux an ADE folder with the binary and CEF beside it,
# zipped or tarred. tauri's NSIS and .deb bundlers copy files CEF 154 no longer ships (tauri-apps/tauri#16702).
# Prints the download and installed size, the numbers ADR 0008 tracks. Usage: package-tauri.sh
set -euo pipefail
cd "$(dirname "$0")/.."

out=dist/tauri
rm -rf "$out"
mkdir -p "$out"

case "$(uname -s)" in
    Darwin)
        installed=$out/ADE.app
        ditto target/release/bundle/macos/ADE.app "$installed"
        scripts/sign-tauri.sh "$installed"
        archive=$out/ADE-macos-arm64.zip
        ditto -c -k --keepParent "$installed" "$archive"
        ;;
    MINGW* | MSYS*)
        installed=$out/ADE
        mkdir "$installed"
        cp target/release/ade-tauri.exe "$installed/"
        cef=$(cygpath "$LOCALAPPDATA")/tauri-cef
        archive=$out/ADE-windows-x86_64.zip
        ;;
    Linux)
        installed=$out/ADE
        mkdir "$installed"
        cp target/release/ade-tauri "$installed/"
        cef=~/.cache/tauri-cef
        archive=$out/ADE-linux-x86_64.tar.gz
        ;;
esac

if [ "$(uname -s)" != Darwin ]; then
    # The newest CEF in the cache is the one the build linked: cef-dll-sys downloads its own version there.
    cp -a "$(ls -d "$cef"/*/cef_*/ | sort -V | tail -1)". "$installed/"
    # bootstrap*.exe launch an app built as a DLL; ade-tauri.exe is an exe that links libcef itself.
    rm -rf "$installed"/{archive.json,cmake,CMakeLists.txt,include,libcef_dll,bootstrap.exe,bootstrapc.exe} "$installed"/*.lib
    # CEF's Linux libcef.so carries its debug info: 1.4 GB of the 1.5 GB folder.
    [ -f "$installed/libcef.so" ] && strip --strip-unneeded "$installed/libcef.so"
    case $archive in
        *.zip) (cd "$out" && 7z a -tzip -mx=9 "$(basename "$archive")" ADE > /dev/null) ;;
        # A user who extracts it gets chrome-sandbox without setuid root; Chromium then needs user namespaces.
        *) tar -C "$out" -czf "$archive" ADE ;;
    esac
fi

mb() { awk -v b="$1" 'BEGIN { printf "%.1f", b / 1048576 }'; }
echo "download_mb $(mb "$(wc -c < "$archive")") $(basename "$archive")"
echo "installed_mb $(mb $(($(du -sk "$installed" | cut -f1) * 1024)))"
