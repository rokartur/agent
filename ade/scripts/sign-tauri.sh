#!/usr/bin/env bash
# Signs the Tauri app bundle inside out: CEF's libraries and framework, each helper app, then the app. The hardened
# runtime blocks V8's JIT unless the helpers carry tauri/entitlements.plist too.
# Signs with ADE_SIGN_IDENTITY ("Developer ID Application: ..."); ad hoc without it.
# Usage: sign-tauri.sh <ADE.app>
set -euo pipefail
app=$1
entitlements=$(cd "$(dirname "$0")/../tauri" && pwd)/entitlements.plist

identity=${ADE_SIGN_IDENTITY:--}
timestamp=--timestamp
[ "$identity" = - ] && timestamp=--timestamp=none
sign() { codesign --force --options runtime "$timestamp" --sign "$identity" "$@"; }

framework="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
for library in "$framework"/Libraries/*.dylib; do sign "$library"; done
sign "$framework"
for helper in "$app"/Contents/Frameworks/*Helper*.app; do sign --entitlements "$entitlements" "$helper"; done
sign --entitlements "$entitlements" "$app"
codesign --verify --deep --strict "$app"
echo "signed $app"
