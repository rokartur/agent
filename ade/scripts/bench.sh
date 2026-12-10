#!/usr/bin/env bash
# Compares two builds on this machine, mechanic 17 in plans/ade.md: rounds alternate A B, then B A, so a load that
# drifts during the run hits both builds. A/A first gives the noise floor: scripts/bench.sh main main.
# Needs a logged-in GUI session with the screen unlocked: scripts/bench.sh main HEAD
# ADE_BENCH_ENV_A and ADE_BENCH_ENV_B set variables for one side: ADE_BENCH_ENV_B=GPUI_VIEW_RETENTION=0 scripts/bench.sh HEAD HEAD
set -euo pipefail
cd "$(dirname "$0")/.."

if [ $# -ne 2 ]; then
    echo "usage: scripts/bench.sh <refA> <refB>" >&2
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
    cargo build --release --locked --quiet --manifest-path "$work/src-$name/Cargo.toml" --target-dir target
    cp target/release/ade "$work/ade-$name"
}

record() {
    echo "$1 $2 $3" >>"$work/results"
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

build "$1" A
if [ "$(git rev-parse "$1^{commit}")" = "$(git rev-parse "$2^{commit}")" ]; then
    cp "$work/ade-A" "$work/ade-B"
else
    build "$2" B
fi

# The bench rule in plans/ade.md: no cargo, rustc or other ade running, 1-minute load under 2.5.
wait_until_quiet() {
    until ! pgrep -qx 'cargo|rustc|ade' && awk '{ exit !($2 < 2.5) }' <<<"$(sysctl -n vm.loadavg)"; do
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

echo "A = $1 ${ADE_BENCH_ENV_A:-}, B = $2 ${ADE_BENCH_ENV_B:-}, $rounds rounds, load $(sysctl -n vm.loadavg)"
printf '%-14s %10s %10s %10s %10s\n' metric "A median" "B median" "A range" "B range"
for metric in start_ms frame_p95_ms stream_cpu_s stream_gcycles stream_p95_ms stream_rss_mb idle_cpu_s hidden_cpu_s terms_peak_mb terms_shown_mb crew_cpu_s crew_rss_mb crew_idle_cpu_s; do
    stats() {
        awk -v n="$1" -v m="$metric" '$1 == n && $2 == m { print $3 }' "$work/results" | sort -n |
            awk '{ v[NR] = $1 } END { printf "%s %s-%s", (NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2), v[1], v[NR] }'
    }
    read -r a_median a_range <<<"$(stats A)"
    read -r b_median b_range <<<"$(stats B)"
    printf '%-14s %10s %10s %10s %10s\n' "$metric" "$a_median" "$b_median" "$a_range" "$b_range"
done
