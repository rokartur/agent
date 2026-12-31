#!/usr/bin/env bash
# Makes the files people download from what package.sh left in dist: Agent.dmg, Agent.exe, or on Linux Agent.AppImage,
# Agent.deb and Agent.rpm.
# The ADE-* archives beside it are what an installed Agent updates from.
set -euo pipefail
cd "$(dirname "$0")/../dist"
pkgid=$(cargo pkgid --locked --manifest-path ../Cargo.toml -p ade)
version=${pkgid##*[@#:]}

case "$(uname -s)" in
    Darwin)
        rm -rf dmg
        mkdir dmg
        ditto Agent.app dmg/Agent.app
        ln -s /Applications dmg/Applications
        # On GitHub's runner it can fail with "Resource busy" while macOS scans the new volume (run 52975437852).
        for try in 1 2 3 4 5; do
            hdiutil create -volname Agent -srcfolder dmg -format UDZO -ov Agent.dmg && break
            [ "$try" -lt 5 ] || exit 1
            sleep 10
        done
        ;;
    MINGW* | MSYS*)
        MSYS_NO_PATHCONV=1 "/c/Program Files (x86)/Inno Setup 6/ISCC.exe" /Q "/DVersion=$version" ../scripts/installer.iss
        ;;
    Linux)
        rm -rf AppDir debian
        cp -R ADE AppDir
        # The user cannot write to any of the three. Without the manifest Agent says it does not update itself, instead of
        # failing at it.
        rm -f AppDir/update-manifest AppDir/update-manifest.sig
        package=debian/agent/usr
        mkdir -p $package/lib $package/share/applications $package/share/icons/hicolor/256x256/apps
        cp -R AppDir $package/lib/agent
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
        cp AppDir/com.rokartur.agent.png $package/share/icons/hicolor/256x256/apps/
        sed 's|^Exec=|Exec=/usr/lib/agent/|' AppDir/com.rokartur.agent.desktop > $package/share/applications/com.rokartur.agent.desktop

        curl -fsSL --retry 3 -o runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
        echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime" | sha256sum -c --quiet
        mksquashfs AppDir squashfs -root-owned -noappend -comp zstd -quiet -no-progress
        cat runtime squashfs > Agent.AppImage
        chmod +x Agent.AppImage

        # Both formats sort 0.1.166~beta.1 before 0.1.166, and an RPM version takes no hyphen.
        version=$(tr - '~' <<< "$version")
        printf 'Source: agent\n\nPackage: agent\nArchitecture: any\n' > debian/control
        depends=$(dpkg-shlibdeps -O -e$package/lib/agent/ade-tauri -e$package/lib/agent/ade-agent | sed -n 's/^shlibs:Depends=//p')
        mkdir debian/agent/DEBIAN
        cat > debian/agent/DEBIAN/control <<EOF
Package: agent
Version: $version
Architecture: amd64
Section: devel
Priority: optional
Maintainer: Artur Rok <rokartur@users.noreply.github.com>
Homepage: https://agent.rokartur.com
Depends: $depends, curl, xdg-utils
Installed-Size: $(du -sk $package | cut -f1)
Description: Coding agents in one window
 Sessions, reviews and pull requests of coding agents on your own plans.
EOF
        dpkg-deb --root-owner-group --build debian/agent Agent.deb
        rpmbuild -bb --quiet --target x86_64 --define "version $version" --define "root $PWD/debian/agent" --define "_topdir $PWD/rpm" \
            --define "_rpmdir $PWD" --define '_rpmfilename Agent.rpm' ../scripts/agent.spec
        ;;
esac
