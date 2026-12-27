#!/bin/bash
# Builds the app.
set -euo pipefail
export OUT=${OUT:-/tmp/out} NAME='single $x' COUNT=3
declare -A map=([a]=1)

build() {
  local target="$1" flags=(--release -p "ade-$NAME")
  if [[ -d "$OUT" && ! -f $OUT/done ]]; then
    cargo build "${flags[@]}" 2>&1 | tee "$OUT/log" || return 1
  elif [ "$COUNT" -gt 2 ]; then
    echo "count: $((COUNT + 1)) of $(ls | wc -l)"
  else
    printf '%s\n' "${target%%.*}" >/dev/null
  fi
}

for file in *.txt; do
  case "$file" in
    a*|b*) rm -f -- "$file" ;;
    *) build "$file" & ;;
  esac
done
while read -r line; do echo "$line"; done < <(git status --short)
cat <<END
Hello $NAME `date`
END
exit $?
