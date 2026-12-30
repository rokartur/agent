#!/usr/bin/env bash
# Makes the file people download from what package.sh left in dist: Agent.dmg, Agent.exe or Agent.AppImage.
# The ADE-* archives beside it are what an installed Agent updates from.
set -euo pipefail
cd "$(dirname "$0")/../dist"

case "$(uname -s)" in
    Darwin)
        rm -rf dmg
        mkdir dmg
        ditto Agent.app dmg/Agent.app
        ln -s /Applications dmg/Applications
        hdiutil create -volname Agent -srcfolder dmg -format UDZO -ov Agent.dmg
        ;;
    MINGW* | MSYS*)
        manifest=$(cargo pkgid --locked --manifest-path ../Cargo.toml -p ade)
        MSYS_NO_PATHCONV=1 "/c/Program Files (x86)/Inno Setup 6/ISCC.exe" /Q "/DVersion=${manifest##*[@#:]}" ../scripts/installer.iss
        ;;
    Linux)
        rm -rf AppDir
        cp -R ADE AppDir
        # The image is read-only. Without the manifest Agent says it does not update itself, instead of failing at it.
        rm -f AppDir/update-manifest AppDir/update-manifest.sig
        ln -s ade-tauri AppDir/AppRun
        cp ../Icon/export/window-256.png AppDir/com.rokartur.agent.png
        ln -s com.rokartur.agent.png AppDir/.DirIcon
        cat > AppDir/com.rokartur.agent.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Agent
Exec=ade-tauri %U
Icon=com.rokartur.agent
Categories=Development;
EOF
        curl -fsSL --retry 3 -o runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
        echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime" | sha256sum -c --quiet
        mksquashfs AppDir squashfs -root-owned -noappend -comp zstd -quiet -no-progress
        cat runtime squashfs > Agent.AppImage
        chmod +x Agent.AppImage
        ;;
esac
