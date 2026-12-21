#!/usr/bin/env bash
# Compares two builds on this machine, mechanic 17 in plans/ade.md: rounds alternate A B, then B A, so a load that
# drifts during the run hits both builds. A/A first gives the noise floor: scripts/bench.sh main main.
# Needs a logged-in GUI session with the screen unlocked: scripts/bench.sh main HEAD
# For uncommitted builds use ADE_BENCH_APP=tauri scripts/bench.sh --packages /absolute/A.app /absolute/B.app
# ADE_BENCH_ENV_A and ADE_BENCH_ENV_B set variables for one side: ADE_BENCH_ENV_B=GPUI_VIEW_RETENTION=0 scripts/bench.sh HEAD HEAD
# ADE_BENCH_APP=tauri measures the Tauri build instead and checks B against the budgets of ADR 0008: it exits 1 when a
# median is over its limit. ADE_BENCH_ENV_B=ADE_BENCH_SLOW_FRAME_MS=25 slows B's frames to see a budget fail; a burn
# shorter than one frame (16.7 ms at 60 Hz) hides inside it.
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
app=${ADE_BENCH_APP:-gpui}
rounds=${ADE_BENCH_ROUNDS:-4}
starts=${ADE_BENCH_STARTS:-5}
work=$(mktemp -d "${TMPDIR:-/tmp}/ade-bench.XXXXXX")
trap 'rm -rf "$work"' EXIT

build() {
    local ref=$1 name=$2
    mkdir "$work/src-$name"
    git archive "$ref" . | tar -x -C "$work/src-$name"
    if [ "$app" = tauri ]; then
        (target=$PWD/target && cd "$work/src-$name/web" && bun install --frozen-lockfile --silent && bun run icons >/dev/null &&
            CARGO_TARGET_DIR="$target" bun run tauri build --bundles app -- --locked --quiet)
        local product
        product=$(jq -er '.productName' "$work/src-$name/tauri/tauri.conf.json")
        cp -R "target/release/bundle/macos/$product.app" "$work/ADE-$name.app"
        return
    fi
    cargo build --release --locked --quiet --manifest-path "$work/src-$name/Cargo.toml" --target-dir target
    cp target/release/ade "$work/ade-$name"
}

record() {
    echo "$1 $2 $3" >>"$work/results"
}

bench_tauri() {
    local name=$1 vars=ADE_BENCH_ENV_$1 metric value
    local exe="$work/ADE-$name.app/Contents/MacOS/ade-tauri"
    # shellcheck disable=SC2206
    local side=(env ${!vars:-})
    for _ in $(seq "$starts"); do
        local start
        start=$("${side[@]}" "$exe" --bench-start | jq -esR '[split("\n")[] | fromjson? | .first_paint_ms | numbers | select(. > 0)] | if length == 1 then first else error("missing or ambiguous first paint") end')
        record "$name" start_ms "$start"
    done
    # The gpui bench's load: 8 sessions of 2,000 chunks at 200 a second.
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

bench() {
    local name=$1 line vars=ADE_BENCH_ENV_$1
    # shellcheck disable=SC2206
    local ade=(env ${!vars:-} "$work/ade-$name")
    for _ in $(seq "$starts"); do
        record "$name" start_ms "$("${ade[@]}" --bench-start)"
    done
    line=$("${ade[@]}" --bench-frames)
    record "$name" frame_p95_ms "$(sed -E 's/.*p95 ([0-9.]+) ms.*/\1/' <<<"$line")"
    "${ade[@]}" --bench-streams >"$work/streams"
    line=$(head -1 "$work/streams")
    record "$name" stream_cpu_s "$(sed -E 's/.* ([0-9.]+) s CPU.*/\1/' <<<"$line")"
    record "$name" stream_gcycles "$(sed -nE 's/.* ([0-9.]+) G cycles.*/\1/p' <<<"$line")"
    record "$name" stream_p95_ms "$(sed -E 's/.*p95 ([0-9.]+) ms.*/\1/' <<<"$line")"
    record "$name" stream_rss_mb "$(sed -E 's/.*peak RSS ([0-9.]+) MB.*/\1/' <<<"$line")"
    record "$name" idle_cpu_s "$(sed -nE 's/^idle: ([0-9.]+) s.*/\1/p' "$work/streams")"
    record "$name" hidden_cpu_s "$(sed -nE 's/^hidden.*: ([0-9.]+) s.*/\1/p' "$work/streams")"
    # Refs from before --bench-rss exit on the unknown flag and leave its rows empty.
    if "${ade[@]}" --bench-rss >"$work/rss"; then
        record "$name" terms_peak_mb "$(sed -nE 's/.*peak RSS ([0-9.]+) MB.*/\1/p' "$work/rss")"
        record "$name" terms_shown_mb "$(sed -nE 's/^showing.*resident ([0-9.]+) MB/\1/p' "$work/rss")"
    fi
    # Refs from before M9 have no --bench-crew.
    if "${ade[@]}" --bench-crew >"$work/crew"; then
        line=$(head -1 "$work/crew")
        record "$name" crew_cpu_s "$(sed -E 's/.* ([0-9.]+) s CPU.*/\1/' <<<"$line")"
        record "$name" crew_rss_mb "$(sed -E 's/.*peak RSS ([0-9.]+) MB.*/\1/' <<<"$line")"
        record "$name" crew_idle_cpu_s "$(sed -nE 's/^idle: ([0-9.]+) s.*/\1/p' "$work/crew")"
    fi
}

if "$packages"; then
    if [ "$app" != tauri ]; then
        echo "--packages requires ADE_BENCH_APP=tauri" >&2
        exit 2
    fi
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
        if [ "$app" = tauri ]; then cp -R "$work/ADE-A.app" "$work/ADE-B.app"; else cp "$work/ade-A" "$work/ade-B"; fi
    else
        build "$2" B
    fi
fi

# The bench rule in plans/ade.md: no cargo, rustc or other ade running, 1-minute load under 2.5.
wait_until_quiet() {
    until ! pgrep -qx 'cargo|rustc|ade|ade-tauri' && awk '{ exit !($2 < 2.5) }' <<<"$(sysctl -n vm.loadavg)"; do
        sleep 10
    done
}

for round in $(seq "$rounds"); do
    if [ $((round % 2)) = 1 ]; then order="A B"; else order="B A"; fi
    for name in $order; do
        wait_until_quiet
        echo "round $round of $rounds: $name, load $(sysctl -n vm.loadavg)" >&2
        if [ "$app" = tauri ]; then bench_tauri "$name"; else bench "$name"; fi
    done
done

# Each metric with the limit ADR 0008 sets for the Tauri build.
if [ "$app" = tauri ]; then
    metrics="start_ms:510 idle_cpu_s:2.4 stream_p95_ms:10.2 stream_rss_mb:1000 term_p95_ms:10.2 flood_mb_per_s echo_p95_ms:11.1 terms_rss_mb:1150"
else
    metrics="start_ms frame_p95_ms stream_cpu_s stream_gcycles stream_p95_ms stream_rss_mb idle_cpu_s hidden_cpu_s terms_peak_mb terms_shown_mb crew_cpu_s crew_rss_mb crew_idle_cpu_s"
fi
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
