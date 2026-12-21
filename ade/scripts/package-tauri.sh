#!/usr/bin/env bash
# Packages the Tauri app from `bun run tauri build` (`--bundles app` on macOS, `--no-bundle` elsewhere) into dist/tauri:
# macOS Agent.app signed by sign-tauri.sh and zipped; Windows and Linux an ADE folder with the binary and CEF beside it,
# zipped or tarred. tauri's NSIS and .deb bundlers copy files CEF 154 no longer ships (tauri-apps/tauri#16702).
# Prints the download and installed size, the numbers ADR 0008 tracks. Usage: package-tauri.sh [--target x86_64-pc-windows-msvc]
#
# With ADE_UPDATE_SIGNING_KEY, the release key's PKCS#8 PEM, the Windows and Linux folder also gets update-manifest and
# update-manifest.sig (ADR 0007): only then does an installed Agent take the package as its update. The archive is
# checked as Agent checks a download before it is kept, and the Windows zip gets its detached ADE-windows-x86_64.zip.sig.
# sign-tauri-update.py signs with no key but the one Agent trusts. Without the key the package is unsigned, as a
# developer's build is, and never updates itself.
set -euo pipefail
# The key goes to the signer alone, through a pipe: it leaves the environment before this script starts any program,
# and no trace prints it.
{ set +x; } 2> /dev/null
update_key=${ADE_UPDATE_SIGNING_KEY-}
unset ADE_UPDATE_SIGNING_KEY
cd "$(dirname "$0")/.."

platform=$(uname -s)
release=target/release
if [ "$#" -gt 0 ]; then
    if [ "$#" -ne 2 ] || [ "$1" != --target ] || [ "$2" != x86_64-pc-windows-msvc ]; then
        echo "usage: scripts/package-tauri.sh [--target x86_64-pc-windows-msvc]" >&2
        exit 2
    fi
    platform=WindowsCross
    release=target/$2/release
    # A cargo-xwin build stores CEF under OUT_DIR instead of the native cache.
    # Only use a complete payload matching the DLL and manifest staged with the exe.
    crate=$(cargo tree --locked -p cef-dll-sys --depth 0 --prefix none --target "$2")
    cef_version=${crate##*+}
    for path in "$release"/build/cef-dll-sys{/,-}*/out/cef_windows_x86_64; do
        if [ -f "$path/archive.json" ] && grep -Fq "cef_binary_${cef_version}+" "$path/archive.json" &&
           cmp -s "$path/archive.json" "$release/archive.json" && cmp -s "$path/libcef.dll" "$release/libcef.dll"; then
            payload=$path
            break
        fi
    done
    : "${payload:?Cannot find the matching Windows CEF runtime in the target directory}"
    test -s "$release/ade-tauri.exe"
fi

out=dist/tauri
rm -rf "$out"
mkdir -p "$out"

case "$platform" in
    Darwin)
        installed=$out/Agent.app
        ditto target/release/bundle/macos/Agent.app "$installed"
        scripts/sign-tauri.sh "$installed"
        archive=$out/ADE-macos-arm64.zip
        ditto -c -k --keepParent "$installed" "$archive"
        ;;
    MINGW* | MSYS* | WindowsCross)
        installed=$out/ADE
        mkdir "$installed"
        cp "$release/ade-tauri.exe" "$installed/"
        if [ "$platform" != WindowsCross ]; then cef=$(cygpath "$LOCALAPPDATA")/tauri-cef; fi
        cef_target=cef_windows_x86_64
        archive=$out/ADE-windows-x86_64.zip
        update_target=windows-x86_64
        ;;
    Linux)
        installed=$out/ADE
        mkdir "$installed"
        cp target/release/ade-tauri "$installed/"
        cef=~/.cache/tauri-cef
        cef_target=cef_linux_x86_64
        archive=$out/ADE-linux-x86_64.tar.gz
        update_target=linux-x86_64
        ;;
esac

if [ "$platform" != Darwin ]; then
    # cef-dll-sys downloads the CEF version after + in its locked crate version.
    # Other builds can leave newer and differently targeted libraries in the same cache.
    if [ "$platform" != WindowsCross ]; then
        crate=$(cargo tree --locked -p cef-dll-sys --depth 0 --prefix none)
        cef_version=${crate##*+}
        payload=$cef/$cef_version/$cef_target
    fi
    cp -a "$payload/." "$installed/"
    # bootstrap*.exe launch an app built as a DLL; ade-tauri.exe is an exe that links libcef itself.
    rm -rf "$installed"/{archive.json,cmake,CMakeLists.txt,include,libcef_dll,bootstrap.exe,bootstrapc.exe} "$installed"/*.lib
    # CEF's Linux libcef.so carries its debug info: 1.4 GB of the 1.5 GB folder.
    [ -f "$installed/libcef.so" ] && strip --strip-unneeded "$installed/libcef.so"
    if [ -n "$update_key" ]; then
        # Windows has python; its python3 may only open the Microsoft Store.
        python=python3
        "$python" -c '' 2> /dev/null || python=python
        # The version the packaged binary carries as CARGO_PKG_VERSION, the one Agent compares.
        pkgid=$(cargo pkgid --locked -p ade-tauri)
        version=${pkgid##*[@#:]}
        printf '%s\n' "$update_key" | "$python" scripts/sign-tauri-update.py sign "$installed" --version "$version" --target "$update_target"
    fi
    case $archive in
        *.zip)
            if [ "$platform" = WindowsCross ] && ! command -v 7z > /dev/null; then
                (cd "$out" && zip -q -X -9 -r "$(basename "$archive")" ADE)
            else
                (cd "$out" && 7z a -tzip -mx=9 "$(basename "$archive")" ADE > /dev/null)
            fi
            ;;
        # A user who extracts it gets chrome-sandbox without setuid root; Chromium then needs user namespaces.
        *) tar -C "$out" -czf "$archive" ADE ;;
    esac
    if [ -n "$update_key" ]; then
        # The archive as an installed Agent reads its download, or no archive.
        "$python" scripts/sign-tauri-update.py verify "$archive" --version "$version" --target "$update_target" || {
            rm -f "$archive"
            exit 1
        }
        # ADR 0007's detached signature of the whole zip, the same 64 bytes `openssl pkeyutl -sign -rawin` makes.
        case $archive in
            *.zip) printf '%s\n' "$update_key" | "$python" scripts/sign-tauri-update.py sign-file "$archive" ;;
        esac
    fi
fi

scripts/size.sh --tauri "$archive" "$installed"
