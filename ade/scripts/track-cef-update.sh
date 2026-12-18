#!/usr/bin/env bash
# Read the checker report from stdin. Only --publish may create a GitHub issue.
set -euo pipefail

case "${1:-}" in
  --dry-run|--publish) mode=$1 ;;
  *) echo "usage: track-cef-update.sh --dry-run|--publish" >&2; exit 2 ;;
esac
body=$(cat)
if [[ -z "$body" ]]; then
  echo "The locked CEF and Chromium are current."
  exit 0
fi

title="Update ADE's bundled CEF and Chromium"
id=$(gh issue list --state open --search "\"$title\" in:title" --json number,title --jq ".[] | select(.title == \"$title\") | .number")
if [[ -n "$id" ]]; then
  echo "An open issue already tracks the update: #${id%%$'\n'*}."
elif [[ "$mode" == --dry-run ]]; then
  printf 'Would open issue: %s\n\n%s\n' "$title" "$body"
else
  printf '%s\n' "$body" | gh issue create --title "$title" --body-file -
fi
