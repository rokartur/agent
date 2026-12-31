#!/usr/bin/env bash
# Compares two builds on this machine, mechanic 17 in plans/ade.md: rounds alternate A B, then B A, so a load that
# drifts during the run hits both builds. A/A first gives the noise floor: scripts/bench.sh main main.
# Needs a logged-in GUI session with the screen unlocked: scripts/bench.sh main HEAD
# For uncommitted builds: scripts/bench.sh --packages /absolute/A.app /absolute/B.app
# A ref from before ADR 0013 builds with its own scripts: package it there and use --packages.
# B is checked against the budgets of ADR 0008, which ADR 0013 keeps: exit 1 when a median is over its limit.
# ADE_BENCH_ENV_A and ADE_BENCH_ENV_B set variables for one side. ADE_BENCH_ENV_B=ADE_BENCH_SLOW_FRAME_MS=25 slows B's
# frames to see a budget fail; a burn shorter than one frame (16.7 ms at 60 Hz) hides inside it.
set -euo pipefail
cd "$(dirname "$0")/.."

packages=false
if [ "${1:-}" = --packages ]; then
    packages=true
    shift
fi
if [ $# -ne 2 ]; then
    echo "usage: scripts/bench.sh <refA> <refB> | --packages /absolute/A.app /absolute/B.app" >&2
    exit 2
fi
rounds=${ADE_BENCH_ROUNDS:-4}
starts=${ADE_BENCH_STARTS:-5}
work=$(mktemp -d "${TMPDIR:-/tmp}/ade-bench.XXXXXX")
trap 'rm -rf "$work"' EXIT

build() {
    local ref=$1 name=$2
    mkdir "$work/src-$name"
    git archive "$ref" . | tar -x -C "$work/src-$name"
    (target=$PWD/target && cd "$work/src-$name" && (cd web && bun install --frozen-lockfile --silent && bun run build >/dev/null) &&
        ln -s "$target" target && CARGO_INCREMENTAL=0 cargo build --release --locked --quiet --features custom-protocol -p ade -p ade-agent -p ade-host --bins && scripts/package.sh >/dev/null)
    mv "$work/src-$name/dist/Agent.app" "$work/ADE-$name.app"
}

record() {
    echo "$1 $2 $3" >>"$work/results"
}

bench() {
    local name=$1 vars=ADE_BENCH_ENV_$1 metric value
    local exe="$work/ADE-$name.app/Contents/MacOS/ade-tauri"
    # shellcheck disable=SC2206
    local side=(env ${!vars:-})
    for _ in $(seq "$starts"); do
        local start
        start=$("${side[@]}" "$exe" --bench-start | jq -esR '[split("\n")[] | fromjson? | .first_paint_ms | numbers | select(. > 0)] | if length == 1 then first else error("missing or ambiguous first paint") end')
        record "$name" start_ms "$start"
    done
    # 8 sessions of 2,000 chunks at 200 a second.
    "${side[@]}" ADE_FAKE_CHUNKS=2000 bun web/bench/run.ts "$exe" streams >"$work/streams"
    "${side[@]}" bun web/bench/run.ts "$exe" terminal >"$work/terminal"
    for metric in idle_cpu_s stream_p95_ms stream_rss_mb; do
        value=$(jq -er --arg key "$metric" '.[$key] | numbers | select(. >= 0)' "$work/streams")
        record "$name" "$metric" "$value"
    done
    for metric in term_p95_ms flood_mb_per_s echo_p95_ms terms_rss_mb; do
        value=$(jq -er --arg key "$metric" '.[$key] | numbers | select(. >= 0)' "$work/terminal")
        record "$name" "$metric" "$value"
    done
}

if "$packages"; then
    for bundle in "$@"; do
        if [[ "$bundle" != /*.app ]] || [ ! -x "$bundle/Contents/MacOS/ade-tauri" ]; then
            echo "Expected an absolute path to a built Agent.app: $bundle" >&2
            exit 2
        fi
    done
    ln -s "$1" "$work/ADE-A.app"
    ln -s "$2" "$work/ADE-B.app"
else
    build "$1" A
    if [ "$(git rev-parse "$1^{commit}")" = "$(git rev-parse "$2^{commit}")" ]; then
        cp -R "$work/ADE-A.app" "$work/ADE-B.app"
    else
        build "$2" B
    fi
fi

# The bench rule in plans/ade.md: no cargo, rustc or ade-tauri running, 1-minute load under 2.5.
wait_until_quiet() {
    until ! pgrep -qx 'cargo|rustc|ade-tauri' && awk '{ exit !($2 < 2.5) }' <<<"$(sysctl -n vm.loadavg)"; do
        sleep 10
    done
}

for round in $(seq "$rounds"); do
    if [ $((round % 2)) = 1 ]; then order="A B"; else order="B A"; fi
    for name in $order; do
        wait_until_quiet
        echo "round $round of $rounds: $name, load $(sysctl -n vm.loadavg)" >&2
        bench "$name"
    done
done

# Each metric with the limit ADR 0008 sets.
metrics="start_ms:510 idle_cpu_s:2.4 stream_p95_ms:10.2 stream_rss_mb:1000 term_p95_ms:10.2 flood_mb_per_s echo_p95_ms:11.1 terms_rss_mb:1150"
over=""
echo "A = $1 ${ADE_BENCH_ENV_A:-}, B = $2 ${ADE_BENCH_ENV_B:-}, $rounds rounds, load $(sysctl -n vm.loadavg)"
printf '%-14s %10s %10s %10s %10s %10s\n' metric "A median" "B median" "A range" "B range" limit
for entry in $metrics; do
    metric=${entry%%:*}
    limit=${entry#"$metric"}
    limit=${limit#:}
    stats() {
        awk -v n="$1" -v m="$metric" '$1 == n && $2 == m { print $3 }' "$work/results" | sort -n |
            awk '{ v[NR] = $1 } END { printf "%s %s-%s", (NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2), v[1], v[NR] }'
    }
    read -r a_median a_range <<<"$(stats A)"
    read -r b_median b_range <<<"$(stats B)"
    printf '%-14s %10s %10s %10s %10s %10s\n' "$metric" "$a_median" "$b_median" "$a_range" "$b_range" "$limit"
    if [ -n "$limit" ] && awk -v b="$b_median" -v l="$limit" 'BEGIN { exit !(b > l) }'; then
        over="$over $metric"
    fi
done
if [ -n "$over" ]; then
    echo "B is over budget:$over" >&2
    exit 1
fi
