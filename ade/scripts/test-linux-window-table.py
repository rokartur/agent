#!/usr/bin/env python3
"""Markdown tables from the results of test-linux-window-matrix.sh.

    test-linux-window-table.py <results dir> keyboard|latency|idle [modes] [window managers]

keyboard  one row per scenario, one column per mode and window manager: ok, FAIL, or - where the scenario does not apply
latency   one row per mode and window manager: steady-state key to page latency, and the time the window stayed deaf after an activation
idle      one row per run: CPU seconds per 60 s, the browser main thread's busy share, whether it spins as tauri-apps/tauri#16189 says
"""

import json
import pathlib
import re
import sys

WMS = ["none", "openbox", "fluxbox", "icewm", "xfwm4", "metacity", "i3"]


def load(path: pathlib.Path):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


def runs(root: pathlib.Path, modes, wms, name):
    for mode in modes:
        for wm in wms:
            yield mode, wm, load(root / f"{mode}-{wm}" / name.format(wm=wm))


def keyboard(root, modes, wms):
    columns = [(mode, wm, data) for mode, wm, data in runs(root, modes, wms, "keyboard-{wm}.json") if data]
    labels = []
    for _, _, data in columns:
        for scenario in data["scenarios"]:
            key = re.match(r"S\d+[a-z]?(\.\d+)?", scenario["label"])
            key = key.group(0) if key else scenario["label"]
            if key not in [k for k, _ in labels]:
                labels.append((key, scenario["label"]))
    print("| scenario | " + " | ".join(f"{mode} {wm}" for mode, wm, _ in columns) + " |")
    print("|---|" + "---|" * len(columns))
    for key, label in labels:
        cells = []
        for _, _, data in columns:
            row = next((s for s in data["scenarios"] if s["label"].startswith(key + " ") or s["label"] == key), None)
            cells.append("." if row is None else "-" if not row.get("applies", True) else "ok" if row.get("pass") else "FAIL")
        print(f"| {label} | " + " | ".join(cells) + " |")
    totals = []
    for _, _, data in columns:
        applicable = [s for s in data["scenarios"] if s.get("applies", True)]
        totals.append(f"{sum(1 for s in applicable if s.get('pass'))}/{len(applicable)}")
    print("| **passed** | " + " | ".join(f"**{t}**" for t in totals) + " |")


def latency(root, modes, wms):
    print("| mode | wm | steady p50 / p95 / max ms (page handler) | keys delivered | deaf after activation p50 / p95 / max ms | cycles with no key |")
    print("|---|---|---|---|---|---|")
    for mode, wm, data in runs(root, modes, wms, "latency-{wm}.json"):
        if not data:
            continue
        s, a = data["steady"], data.get("activationSummary") or {}
        d = a.get("deafMs") or {}
        print(f"| {mode} | {wm} | {s['handlerMs']['p50']} / {s['handlerMs']['p95']} / {s['handlerMs']['max']} | {s['delivered']}/{s['sent']} | {d.get('p50')} / {d.get('p95')} / {d.get('max')} | {a.get('neverDelivered')}/{a.get('cycles')} |")


def idle(root, modes, wms):
    print("| run | CPU s / 60 s | budget | browser main thread busy | its voluntary switches | spins as #16189 | module log |")
    print("|---|---|---|---|---|---|---|")
    for path in sorted(root.glob("*/idle-*.json")):
        data = load(path)
        if not data:
            continue
        main = data.get("browserMainThread") or {}
        log = "; ".join(line.split("ade: linux window: ")[-1][:70] for line in data.get("moduleLog", [])) or "-"
        print(f"| {path.parent.name} {data.get('tag') or ''} {'cdp' if data.get('withCdp') else ''} | {data['cpuPer60s']} | {data['budgetPer60s']} | {main.get('busyPct')} % | {main.get('voluntarySwitches')} | {data['spinsLikeIssue16189']} | {log} |")


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    root = pathlib.Path(sys.argv[1])
    kind = sys.argv[2]
    modes = sys.argv[3].split() if len(sys.argv) > 3 else sorted({p.name.split("-")[0] for p in root.iterdir() if p.is_dir()})
    wms = sys.argv[4].split() if len(sys.argv) > 4 else WMS
    {"keyboard": keyboard, "latency": latency, "idle": idle}[kind](root, modes, wms)


main()
