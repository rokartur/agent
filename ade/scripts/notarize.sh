#!/usr/bin/env bash
# Notarizes and staples dist/Agent.app from scripts/bundle.sh, signed with a Developer ID, then writes dist/Agent.zip.
# Needs a notarytool keychain profile, ade-notary unless ADE_NOTARY_PROFILE names another:
#   xcrun notarytool store-credentials ade-notary --apple-id <id> --team-id N529W98U62
set -euo pipefail
cd "$(dirname "$0")/.."

profile=${ADE_NOTARY_PROFILE:-ade-notary}

rm -f dist/Agent.zip
ditto -c -k --keepParent dist/Agent.app dist/Agent.zip
xcrun notarytool submit dist/Agent.zip --keychain-profile "$profile" --wait
xcrun stapler staple dist/Agent.app
spctl --assess --type execute -vv dist/Agent.app
# The zip again, so it carries the stapled ticket and opens offline.
rm dist/Agent.zip
ditto -c -k --keepParent dist/Agent.app dist/Agent.zip
echo "wrote dist/Agent.zip"
