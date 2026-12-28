#!/usr/bin/env bash
# Signs the Tauri app bundle inside out: CEF's libraries and framework, each helper app, the voice engine and the Dock
# plug-in, then the app. The hardened runtime blocks V8's JIT unless the helpers carry tauri/entitlements.plist too.
# Signs with ADE_SIGN_IDENTITY ("Developer ID Application: ..."); ad hoc without it.
# Usage: sign-tauri.sh <Agent.app>
set -euo pipefail
app=$1
entitlements=$(cd "$(dirname "$0")/../tauri" && pwd)/entitlements.plist

identity=${ADE_SIGN_IDENTITY:--}
flags=(--timestamp --options runtime)
# The hardened runtime's library validation refuses an ad hoc signed CEF framework: it has no team to match.
[ "$identity" = - ] && flags=(--timestamp=none)
sign() { codesign --force "${flags[@]}" --sign "$identity" "$@"; }

framework="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
for library in "$framework"/Libraries/*.dylib; do sign "$library"; done
sign "$framework"
for helper in "$app"/Contents/Frameworks/*Helper*.app; do sign --entitlements "$entitlements" "$helper"; done
sign --identifier com.rokartur.agent.voice --entitlements "$(dirname "$entitlements")/voice-entitlements.plist" "$app/Contents/MacOS/ade-voice"
sign "$app/Contents/PlugIns/AgentDockTile.docktileplugin"
sign --entitlements "$entitlements" "$app"
# An installed Agent checks this identifier when it accepts the signed replacement.
requirement='identifier "com.rokartur.agent"'
if [[ "$identity" != - ]]; then
    requirement+=' and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "N529W98U62"'
fi
codesign --verify --deep --strict "-R=$requirement" "$app"
echo "signed $app"
