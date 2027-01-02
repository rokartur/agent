#!/usr/bin/env bash
# Packages into dist the app that these three built, in this order:
#   cargo fetch --locked
#   (cd web && bun run build)
#   CARGO_INCREMENTAL=0 cargo build --release --locked --features custom-protocol -p ade -p ade-agent -p ade-host --bins
# macOS gets Agent.app signed by sign.sh and zipped; Windows and Linux an ADE folder with the binary, zipped or tarred.
# The binary holds the window's page. Beside it go ade-agent, the agent the app brings of its own, the command-line tools
# it runs (tools.sh), and web, the same build again, of which phones and browsers get their page.
# Prints the download and installed size. Usage: package.sh [--target x86_64-pc-windows-msvc]
# ADE_PROFILE=debug packages a debug build.
#
# An installed Agent takes a package as its update only with the names it already has: Agent.app with the identifier
# com.rokartur.agent, the folder ADE, and in both the executable ade-tauri, the name from the versions built on Tauri.
#
# With ADE_UPDATE_SIGNING_KEY, the release key's PKCS#8 PEM, the Windows and Linux folder also gets update-manifest and
# update-manifest.sig (ADR 0007): only then does an installed Agent take the package as its update. The archive is
# checked as Agent checks a download before it is kept, and the Windows zip gets its detached ADE-windows-x86_64.zip.sig.
# sign-update.py signs with no key but the one Agent trusts. Without the key the package is unsigned, as a developer's
# build is, and never updates itself.
set -euo pipefail
# The key goes to the signer alone, through a pipe: it leaves the environment before this script starts any program,
# and no trace prints it.
{ set +x; } 2> /dev/null
update_key=${ADE_UPDATE_SIGNING_KEY-}
unset ADE_UPDATE_SIGNING_KEY
cd "$(dirname "$0")/.."

platform=$(uname -s)
release=target/${ADE_PROFILE:-release}
if [ "$#" -gt 0 ]; then
    if [ "$#" -ne 2 ] || [ "$1" != --target ] || [ "$2" != x86_64-pc-windows-msvc ]; then
        echo "usage: scripts/package.sh [--target x86_64-pc-windows-msvc]" >&2
        exit 2
    fi
    platform=WindowsCross
    release=target/$2/release
fi

[ -f web/dist/mobile.html ] || { echo "no web/dist/mobile.html: run bun run build in ade/web first" >&2; exit 1; }
if grep -q '"crates":\[\]' web/dist/licenses/packages.json; then
    echo "the page was built without the Rust crates' licenses: run cargo fetch --locked here, then bun run build in ade/web" >&2
    exit 1
fi
out=dist
rm -rf "$out"
mkdir -p "$out"
# The version the packaged binary carries as CARGO_PKG_VERSION, the one Agent compares.
pkgid=$(cargo pkgid --locked -p ade)
version=${pkgid##*[@#:]}

# Writes $1/Contents/Info.plist: what the system reads about the app, with the icon actool compiled beside it.
info_plist() {
    cat > "$1/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>Agent</string>
	<key>CFBundleDisplayName</key><string>Agent</string>
	<key>CFBundleExecutable</key><string>ade-tauri</string>
	<key>CFBundleIdentifier</key><string>com.rokartur.agent</string>
	<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>CFBundleIconFile</key><string>AppIcon</string>
	<key>CFBundleIconName</key><string>AppIcon</string>
	<!-- The Dock shows the icon chosen in Settings through this plug-in while Agent is closed. -->
	<key>NSDockTilePlugIn</key><string>AgentDockTile.docktileplugin</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
	<key>LSMinimumSystemVersion</key><string>13.3</string>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key><true/>
	<!-- The browser opens http:// pages too: a page's own server, a router. -->
	<key>NSAppTransportSecurity</key>
	<dict>
		<key>NSAllowsArbitraryLoadsInWebContent</key><true/>
	</dict>
	<key>CFBundleURLTypes</key>
	<array>
		<dict>
			<key>CFBundleURLName</key><string>com.rokartur.agent agent</string>
			<key>CFBundleURLSchemes</key><array><string>agent</string></array>
			<key>CFBundleTypeRole</key><string>Editor</string>
		</dict>
		<dict>
			<key>CFBundleURLName</key><string>Web site URL</string>
			<key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array>
			<key>CFBundleTypeRole</key><string>Viewer</string>
		</dict>
	</array>
	<key>CFBundleDocumentTypes</key>
	<array>
		<dict>
			<key>CFBundleTypeName</key><string>Web page</string>
			<key>CFBundleTypeExtensions</key>
			<array><string>html</string><string>htm</string><string>xhtml</string><string>xhtm</string></array>
			<key>LSItemContentTypes</key><array><string>public.html</string><string>public.xhtml</string></array>
			<key>CFBundleTypeRole</key><string>Viewer</string>
			<key>LSHandlerRank</key><string>Alternate</string>
		</dict>
	</array>
</dict>
</plist>
PLIST
    # The microphone and speech recognition reasons, which build.rs also embeds in the bare binary.
    /usr/libexec/PlistBuddy -c "Merge Info.plist" "$1/Contents/Info.plist" > /dev/null
    plutil -lint "$1/Contents/Info.plist" > /dev/null
}

case "$platform" in
    Darwin)
        installed=$out/Agent.app
        contents=$installed/Contents
        mkdir -p "$contents/MacOS" "$contents/Resources"
        cp "$release/ade" "$contents/MacOS/ade-tauri"
        cp "$release/ade-voice" "$contents/MacOS/ade-voice"
        cp "$release/ade-agent" "$contents/MacOS/ade-agent"
        cp -R web/dist "$contents/Resources/web"
        scripts/tools.sh macos-arm64 "$contents/Resources/tools"
        # actool writes nothing and exits 0 unless the icon is named after --app-icon, hence Icon/AppIcon.icon.
        partial=$(mktemp)
        xcrun actool Icon/AppIcon.icon --compile "$contents/Resources" --platform macosx \
            --minimum-deployment-target 13.0 --app-icon AppIcon --output-partial-info-plist "$partial" \
            --errors --warnings --output-format human-readable-text > /dev/null
        rm "$partial"
        [[ -f $contents/Resources/Assets.car && -f $contents/Resources/AppIcon.icns ]] || { echo "actool wrote no icon" >&2; exit 1; }
        plugin=$contents/PlugIns/AgentDockTile.docktileplugin/Contents
        mkdir -p "$plugin/MacOS"
        cp dock-tile/Info.plist "$plugin/Info.plist"
        clang -bundle -fobjc-arc -Os -arch arm64 -mmacosx-version-min=11.0 -framework AppKit dock-tile/DockTile.m -o "$plugin/MacOS/AgentDockTile"
        info_plist "$installed"
        scripts/sign.sh "$installed"
        archive=$out/ADE-macos-arm64.zip
        ditto -c -k --keepParent "$installed" "$archive"
        ;;
    MINGW* | MSYS* | WindowsCross)
        installed=$out/ADE
        mkdir "$installed"
        cp "$release/ade.exe" "$installed/ade-tauri.exe"
        cp "$release/ade-agent.exe" "$installed/"
        cp -R web/dist "$installed/web"
        scripts/tools.sh windows-x64 "$installed/tools"
        archive=$out/ADE-windows-x86_64.zip
        update_target=windows-x86_64
        ;;
    Linux)
        installed=$out/ADE
        mkdir "$installed"
        cp "$release/ade" "$installed/ade-tauri"
        cp "$release/ade-agent" "$installed/"
        cp -R web/dist "$installed/web"
        scripts/tools.sh linux-x64-baseline "$installed/tools"
        archive=$out/ADE-linux-x86_64.tar.gz
        update_target=linux-x86_64
        ;;
esac

if [ "$platform" != Darwin ]; then
    if [ -n "$update_key" ]; then
        # Windows has python; its python3 may only open the Microsoft Store.
        python=python3
        "$python" -c '' 2> /dev/null || python=python
        printf '%s\n' "$update_key" | "$python" scripts/sign-update.py sign "$installed" --version "$version" --target "$update_target"
    fi
    case $archive in
        *.zip)
            if [ "$platform" = WindowsCross ] && ! command -v 7z > /dev/null; then
                (cd "$out" && zip -q -X -9 -r "$(basename "$archive")" ADE)
            else
                (cd "$out" && 7z a -tzip -mx=9 "$(basename "$archive")" ADE > /dev/null)
            fi
            ;;
        *) tar -C "$out" -czf "$archive" ADE ;;
    esac
    if [ -n "$update_key" ]; then
        # The archive as an installed Agent reads its download, or no archive.
        "$python" scripts/sign-update.py verify "$archive" --version "$version" --target "$update_target" || {
            rm -f "$archive"
            exit 1
        }
        # ADR 0007's detached signature of the whole zip, the same 64 bytes `openssl pkeyutl -sign -rawin` makes.
        case $archive in
            *.zip) printf '%s\n' "$update_key" | "$python" scripts/sign-update.py sign-file "$archive" ;;
        esac
    fi
fi

scripts/size.sh "$archive" "$installed"
