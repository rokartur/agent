#!/usr/bin/env bash
# Notarizes and staples an app signed with a Developer ID, then zips it.
# Needs a notarytool keychain profile, ade-notary unless ADE_NOTARY_PROFILE names another:
#   xcrun notarytool store-credentials ade-notary --apple-id <id> --team-id N529W98U62
# ADE_NOTARY_KEYCHAIN names the keychain file that holds it, when it is not the login keychain.
# Usage: notarize.sh <app> <zip>
set -euo pipefail
cd "$(dirname "$0")/.."

profile=${ADE_NOTARY_PROFILE:-ade-notary}
app=${1:?names no app}
zip=${2:?names no zip}

rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
xcrun notarytool submit "$zip" --keychain-profile "$profile" ${ADE_NOTARY_KEYCHAIN:+--keychain "$ADE_NOTARY_KEYCHAIN"} --wait
xcrun stapler staple "$app"
spctl --assess --type execute -vv "$app"
# The zip again, so it carries the stapled ticket and opens offline.
rm "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "wrote $zip"
