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

# The newest CEF of the branch tauri-runtime-cef links, for Chromium's security fixes: cef-dll-sys compiles against an
# older build, and its download-cef cannot unpack CEF's .tar.xz archives. A branch keeps one API and one set of exports.
cef_build=156.0.35+gee5e2fa+chromium-156.0.8078.149

platform=$(uname -s)
release=target/release
case "$platform" in
    Darwin) cef=~/Library/Caches/tauri-cef ;;
    Linux) cef=~/.cache/tauri-cef ;;
    *) cef=$(cygpath "$LOCALAPPDATA")/tauri-cef ;;
esac
if [ "$#" -gt 0 ]; then
    if [ "$#" -ne 2 ] || [ "$1" != --target ] || [ "$2" != x86_64-pc-windows-msvc ]; then
        echo "usage: scripts/package-tauri.sh [--target x86_64-pc-windows-msvc]" >&2
        exit 2
    fi
    platform=WindowsCross
    release=target/$2/release
    test -s "$release/ade-tauri.exe"
fi

# Sets $payload to $cef_build for $1, CEF's name of the platform, downloaded once and only with the SHA-256 $2.
fetch_cef() {
    payload=$cef/$cef_build/$1
    [ -d "$payload" ] && return
    mkdir -p "$cef/$cef_build"
    local part
    part=$(mktemp -d "$cef/$cef_build/part.XXXXXX")
    curl -fsSL --retry 3 -o "$part/cef.tar.xz" "https://cef-builds.spotifycdn.com/cef_binary_${cef_build//+/%2B}_$1_minimal.tar.xz"
    echo "$2  $part/cef.tar.xz" | sha256sum -c - > /dev/null
    mkdir "$part/cef"
    # Git Bash's tar may have no xz to call; macOS's reads .tar.xz itself.
    if command -v cygpath > /dev/null; then
        7z x -so "$part/cef.tar.xz" | tar -xf - -C "$part/cef" --strip-components 1
    else
        tar -xJf "$part/cef.tar.xz" -C "$part/cef" --strip-components 1
    fi
    mv "$part/cef" "$payload"
    rm -r "$part"
}

out=dist/tauri
rm -rf "$out"
mkdir -p "$out"

case "$platform" in
    Darwin)
        installed=$out/Agent.app
        ditto target/release/bundle/macos/Agent.app "$installed"
        fetch_cef macosarm64 0e5581353f2afa0dcc514a11e64a69e3b168da04d5e85d92b8c820b69847d6fd
        framework="Chromium Embedded Framework.framework"
        rm -r "$installed/Contents/Frameworks/$framework"
        ditto "$payload/Release/$framework" "$installed/Contents/Frameworks/$framework"
        scripts/sign-tauri.sh "$installed"
        archive=$out/ADE-macos-arm64.zip
        ditto -c -k --keepParent "$installed" "$archive"
        ;;
    MINGW* | MSYS* | WindowsCross)
        installed=$out/ADE
        mkdir "$installed"
        cp "$release/ade-tauri.exe" "$installed/"
        fetch_cef windows64 4220c0606d745d0b1e2f0e268dedb98843137e22466efde4e190094d9ea89699
        archive=$out/ADE-windows-x86_64.zip
        update_target=windows-x86_64
        ;;
    Linux)
        installed=$out/ADE
        mkdir "$installed"
        cp target/release/ade-tauri tauri/icons/icon.png "$installed/"
        fetch_cef linux64 97cfc0203daef493db706a177155d45ff086f6f34c6cf7dda9869c11f8cae663
        archive=$out/ADE-linux-x86_64.tar.gz
        update_target=linux-x86_64
        ;;
esac

if [ "$platform" != Darwin ]; then
    cp -a "$payload"/{Release,Resources}/. "$installed/"
    # bootstrap*.exe launch an app built as a DLL; ade-tauri.exe is an exe that links libcef itself.
    rm -f "$installed"/{bootstrap.exe,bootstrapc.exe} "$installed"/*.lib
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

scripts/size.sh "$archive" "$installed"
