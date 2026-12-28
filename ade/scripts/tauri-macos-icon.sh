#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# The catalog lets the Dock select the system icon appearance and apply its mask and margins.
out="$PWD/tauri/icons/macos"
mkdir -p "$out"
xcrun actool "$PWD/Icon/AppIcon.icon" --compile "$out" --platform macosx \
    --minimum-deployment-target 11.0 --app-icon AppIcon \
    --output-partial-info-plist "$out/icon-info.plist" --errors --warnings --output-format human-readable-text
# actool rewrites this partial plist on each build. Tauri merges it into the final app bundle.
plutil -replace NSMicrophoneUsageDescription -string 'Agent records your voice only while you dictate or record audio.' "$out/icon-info.plist"
plutil -replace NSSpeechRecognitionUsageDescription -string 'Agent turns your dictation into text on this Mac.' "$out/icon-info.plist"
# The Dock shows the icon chosen in Settings through this plug-in while Agent is closed.
plutil -replace NSDockTilePlugIn -string AgentDockTile.docktileplugin "$out/icon-info.plist"
plugin="$out/AgentDockTile.docktileplugin/Contents"
mkdir -p "$plugin/MacOS"
cp tauri/dock-tile/Info.plist "$plugin/Info.plist"
clang -bundle -fobjc-arc -Os -arch arm64 -mmacosx-version-min=11.0 -framework AppKit tauri/dock-tile/DockTile.m -o "$plugin/MacOS/AgentDockTile"
test -s "$out/Assets.car" && test -s "$out/AppIcon.icns"
