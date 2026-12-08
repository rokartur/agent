#!/usr/bin/env bash
# Builds dist/Agent.app: the release binary as Contents/MacOS/Agent, the icon from Icon/AppIcon.icon, an ad-hoc signature.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/Agent.app

cargo build --release --locked
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/ade "$app/Contents/MacOS/Agent"

# actool writes nothing and exits 0 unless the icon is named after --app-icon, hence Icon/AppIcon.icon.
xcrun actool Icon/AppIcon.icon --compile "$app/Contents/Resources" --platform macosx \
    --minimum-deployment-target 11.0 --app-icon AppIcon \
    --output-partial-info-plist "$(mktemp)" --errors --warnings --output-format human-readable-text
[[ -f $app/Contents/Resources/Assets.car && -f $app/Contents/Resources/AppIcon.icns ]] || { echo "actool wrote no icon"; exit 1; }

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>Agent</string>
	<key>CFBundleDisplayName</key><string>Agent</string>
	<key>CFBundleExecutable</key><string>Agent</string>
	<key>CFBundleIdentifier</key><string>com.rokartur.agent</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>CFBundleIconFile</key><string>AppIcon</string>
	<key>CFBundleIconName</key><string>AppIcon</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
	<key>LSMinimumSystemVersion</key><string>11.0</string>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null

# shortcut: ad-hoc signature so Gatekeeper runs it on this Mac only, M8 signs with a Developer ID and notarizes.
codesign --force --sign - "$app"
echo "wrote $app"
