#!/usr/bin/env bash
# Notarizes and staples an app signed with a Developer ID, then zips it: dist/Agent.app from scripts/bundle.sh into
# dist/Agent.zip unless the arguments name another app and zip.
# Needs a notarytool keychain profile, ade-notary unless ADE_NOTARY_PROFILE names another:
#   xcrun notarytool store-credentials ade-notary --apple-id <id> --team-id N529W98U62
# Usage: notarize.sh [app] [zip]
set -euo pipefail
cd "$(dirname "$0")/.."

profile=${ADE_NOTARY_PROFILE:-ade-notary}
app=${1:-dist/Agent.app}
zip=${2:-dist/Agent.zip}

rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
xcrun notarytool submit "$zip" --keychain-profile "$profile" --wait
xcrun stapler staple "$app"
spctl --assess --type execute -vv "$app"
# The zip again, so it carries the stapled ticket and opens offline.
rm "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "wrote $zip"
