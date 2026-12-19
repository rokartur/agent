#!/usr/bin/env bash
# Exercise the scheduled job's issue creation and deduplication without publishing to GitHub.
set -euo pipefail
tracker="$(dirname "$0")/track-cef-update.sh"
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ade-tauri-516-test.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
export scratch
gh() {
  case "$1 $2" in
    "issue list") echo list >> "$scratch/calls"; cat "$scratch/open" ;;
    "issue create")
      [[ $# == 6 && "$3" == --title && "$4" == "Update ADE's bundled CEF and Chromium" && "$5" == --body-file && "$6" == - ]] || return 2
      echo create >> "$scratch/calls"
      cat > "$scratch/created"
      ;;
    *) return 2 ;;
  esac
}
export -f gh
: > "$scratch/open"
printf '%s\n' 'ADE bundles an older CEF build.' 'A newer release is available.' > "$scratch/report"
"$tracker" --dry-run < "$scratch/report" > "$scratch/preview"
grep -Fxq "Would open issue: Update ADE's bundled CEF and Chromium" "$scratch/preview"
tail -n 2 "$scratch/preview" | cmp - "$scratch/report"
[[ $(cat "$scratch/calls") == list && ! -e "$scratch/created" ]]

"$tracker" --publish < "$scratch/report"
cmp "$scratch/report" "$scratch/created"
[[ $(cat "$scratch/calls") == $'list\nlist\ncreate' ]]

echo 42 > "$scratch/open"
: > "$scratch/calls"
for mode in --dry-run --publish; do
  "$tracker" "$mode" < "$scratch/report" | grep -Fq '#42'
done
[[ $(cat "$scratch/calls") == $'list\nlist' ]]

: > "$scratch/calls"
"$tracker" --publish </dev/null | grep -Fq current
[[ ! -s "$scratch/calls" ]]
