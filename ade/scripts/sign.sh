#!/usr/bin/env bash
# Signs the app bundle inside out: the voice engine, the agent, its tools and the Dock plug-in, then the app, with the hardened runtime notarization needs.
# Signs with ADE_SIGN_IDENTITY ("Developer ID Application: ..."); ad hoc without it.
# Usage: sign.sh <Agent.app>
set -euo pipefail
app=$1
ade=$(cd "$(dirname "$0")/.." && pwd)

identity=${ADE_SIGN_IDENTITY:--}
timestamp=--timestamp
[ "$identity" = - ] && timestamp=--timestamp=none
sign() { codesign --force "$timestamp" --options runtime --sign "$identity" "$@"; }

sign --identifier com.rokartur.agent.voice --entitlements "$ade/voice.entitlements" "$app/Contents/MacOS/ade-voice"
sign --identifier com.rokartur.agent.engine "$app/Contents/MacOS/ade-agent"
tools=$app/Contents/Resources/tools
sign "$tools"/{rg,fd,jq} "$tools"/.agent-blood/bin/*
sign "$app/Contents/PlugIns/AgentDockTile.docktileplugin"
sign --entitlements "$ade/Agent.entitlements" "$app"
# An installed Agent checks this identifier when it accepts the signed replacement.
requirement='identifier "com.rokartur.agent"'
if [[ "$identity" != - ]]; then
    requirement+=' and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "N529W98U62"'
fi
codesign --verify --deep --strict "-R=$requirement" "$app"
echo "signed $app"
