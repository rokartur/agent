# Plan: ADE, a native agent development environment

> 2026-12-31: ADE is a React interface in the system web view, on Tauri 3 (`ade/src`, `ade/host`, `ade/core`, `ade/web`): `docs/adr/0013-the-interface-is-react-in-the-system-web-view-on-tauri-3.md`. This file is the design history before it.

Status: M0 to M13 and M15 done (`ade/`), M14 open: see each milestone's "measured" and "state" notes. Written 2026-12-07.

> 2026-12-26: the gpui app this plan describes ended with v0.1.138 (#517); its code is in tag `v0.1.138`. ADE is the Tauri app of ADR 0008 (`ade/core`, `ade/tauri`, `ade/web`). This file is its design history: the measurements, milestones, "Architecture", "Build profiles" and gpui budgets describe the old app. What still holds: the feature and UI inventories, the mechanics, "Store" and "Budgets for the Tauri build".

## What it is

One native window to run many coding agents in parallel, each in its own git worktree, to talk to them in a chat view or in their own terminal UI, and to review what they changed. Rust, `gpui-fast` (retained mode) through `gpui-kit` components. One binary, no Electron, no bundled browser. The rewrite on Tauri with one bundled Chromium (#490) reverses this: see `docs/adr/0008-ade-runs-on-one-chromium-through-tauris-cef-runtime.md`.

It ranks two things above every feature: the smallest download and the fastest start and frame. A feature that breaks a budget in "Budgets" does not ship until it fits.

## Baseline, measured 2026-12-07

All builds: Rust 1.100.0, arm64 macOS, on the Studio (Apple M1 Max), profile `size` (opt-level s, fat LTO, 1 codegen unit, panic abort, strip) unless a row says otherwise.

### The window

Probe: a window with one label and one button, `gpui-kit 0.13.0` with `default-features = false, features = ["gpui-fast", "component"]` (gpui-fast 0.1.22 from crates.io). Source in `~/.cache/ade-probe`.

| Build | Binary | gzip | Clean build |
| :- | -: | -: | -: |
| `size` | 9.30 MB | 4.27 MB | 156 s |
| `size` without the `assets` feature | 9.25 MB | 4.26 MB | 63 s (warm deps) |
| `speed`: opt-level 3, thin LTO, 16 codegen units, strip | 18.00 MB | 7.14 MB | 89 s (warm deps) |

Run on the MacBook (M1 Max), 3 s after launch, window idle: 93.5 MB RSS, 0.26 s CPU time in total, 6 threads. The dependency graph has 509 crates by the probe's count; `scripts/size.sh` counts 403 (`cargo tree -e normal,build`, unique name and version), and that count is the one the budget uses.

### M0, measured 2026-12-07

`ade/` with the empty three-pane layout (`h_resizable`), `gpui-kit =0.13.0` with `gpui-fast`, `component`, `assets`. Built and run on the Studio (M1 Max, 60 Hz display, logged-in GUI session, screen unlocked). A first run behind the lock screen measured start at 269 to 310 ms for every variant, so a locked screen nearly doubles it; bench with the screen unlocked.

`scripts/size.sh`: binary 9.39 MB, zip of the binary 4.32 MB, 403 crates. With `ADE_MAX_BINARY_MB=10` it exits 0; with `ADE_MAX_BINARY_MB=9` it prints `FAIL binary_mb 9.39 > 9` and exits 1.

`ade --bench-start`: from the kernel's process start time (`proc_pidinfo`) to the frame tick after the first frame is presented, so it includes up to one refresh interval (16.7 ms at 60 Hz). Ten runs after one warm-up run.

`ade --bench-frames`: 500 full frames (`Window::refresh`, then `Window::draw`: render, layout and paint, without GPU submission) of the three panes with 200 rows of text in the thread pane. Three runs each.

| Release variant | Binary | Start, 10 runs | Frame p50 | Frame p95 |
| :- | -: | -: | -: | -: |
| all `s` (ships) | 9.39 MB | 147 to 159 ms | 0.55 ms | 0.55 to 0.56 ms |
| all `3`, fat LTO | 11.58 MB | 146 to 167 ms | 0.45 ms | 0.46 ms |
| `s`, the six render packages at `3` | 9.88 MB | 141 to 158 ms | 0.48 ms | 0.49 to 0.50 ms |

Every variant holds the 8.3 ms frame budget with more than 7 ms to spare, so the smallest one ships: `[profile.release]` as written in "Build profiles". `opt-level = 3` buys 0.1 ms per frame for 2.2 MB. Start time does not depend on the variant and sits at the 150 ms target; where the time goes is not measured yet.

### M1, measured 2026-12-07

The M1 window: thread view, composer, Linear palette with the system accent, the title bar header. Same Studio, same benches, release profile `s`.

`scripts/size.sh`: binary 12.22 MB, zip 5.66 MB, 404 crates, all under the budgets.

| Build | Start, 6 runs | Frame p50 | Frame p95 |
| :- | -: | -: | -: |
| M0 (`HEAD`), rebuilt the same hour | 266 to 276 ms | 0.59 ms | 0.59 to 0.60 ms |
| M1 | 249 to 262 ms | 0.53 ms | 0.54 to 0.58 ms |

Start missed the 175 ms budget in this session for both builds, M0 included, so the Studio, not M1, moved: the load average was 2.9 with the screen unlocked. M1 adds no start time over M0. Rerun both on an idle Studio before M2.

### M2, measured 2026-12-08

`ade --bench-streams`: 8 sessions, each on the fake agent (`ade --fake-agent`) streaming 2,000 text chunks at 200 per second, a paragraph every 20 chunks; the window draws each frame as retention leaves it. Then 12 s to settle and 10 s of idle, then all 8 sessions working with the window hidden for 10 s. CPU is the ADE process only (`getrusage`), scaled to 60 s. Studio, release profile `s`, runs in the order on, off, off, on.

`scripts/size.sh`: binary 12.46 MB, zip 5.77 MB, 404 crates.

| Retention | Stream CPU | Frame p50 | Frame p95 | Peak RSS | Idle CPU / 60 s | Hidden, 8 working / 60 s |
| :- | -: | -: | -: | -: | -: | -: |
| on | 4.54 s | 4.44 ms | 7.84 ms | 118.6 MB | 0.093 s | 0.005 s |
| off | 4.01 s | 3.60 ms | 7.54 ms | 103.8 MB | 0.012 s | 0.003 s |
| off | 3.21 s | 2.13 ms | 5.74 ms | 104.1 MB | 0.005 s | 0.010 s |
| on | 4.21 s | 4.80 ms | 8.46 ms | 121.7 MB | 0.011 s | 0.007 s |

Idle and hidden CPU pass the 0.1 s budget; RSS passes 200 MB. Two checks fail. Frame p95 sits at the 8.3 ms budget (7.84 and 8.46 ms). Retention off is not worse but better, in CPU, frame time and RSS, so the M2 check "measurably worse with `GPUI_VIEW_RETENTION=0`" fails; where the retained path spends its time is not measured yet. With one 2,000-chunk paragraph instead (no paragraph breaks) both modes overlap at p95 6.1 to 8.7 ms.

Rerun after the fix below, same bench, order off then on, Studio under other builds (load average 13 to 19), so read the two rows against each other:

| Retention | Stream CPU | Frame p50 | Frame p95 | Peak RSS | Idle CPU / 60 s | Hidden, 8 working / 60 s | Root view renders |
| :- | -: | -: | -: | -: | -: | -: | -: |
| off | 3.83 s | 4.13 ms | 6.74 ms | 102.7 MB | 0.007 s | 0.006 s | 753 |
| on | 3.03 s | 3.38 ms | 5.22 ms | 111.2 MB | 0.005 s | 0.002 s | 2 |

The cause was reads, not notifies: gpui-fast draws a view again when any entity it read while rendering changed, and the title bar, the sidebar and the composer each read a session in `render`, which a stream changes every frame, so the root and everything under it rendered every frame. Each now copies what it shows when the session notifies (`Ade::agent` and `project`, `Sidebar::shown`, `Composer::drawn`) and reads only the copy. Retention off is now worse by 21% CPU and 1.5 ms p95, and p95 is under the 8.3 ms budget in both modes, so the M2 check passes. The sidebar, composer and thread still render once a frame while sessions stream: the sidebar for its spinners, the thread for its text; the composer's cause is not found yet.

Two idle costs found on the way: the kit's caret blinks forever by default, 2 redraws a second while the composer has focus, so ADE stops it after 10 s without input (`ui/theme.rs`); and the kit fades streamed text in over 10 s after its last chunk, redrawing the thread, so the bench settles 12 s before it measures idle.

### M2, closed 2026-12-08

`scripts/bench.sh` on `main` (020c8ff), Studio, 4 rounds in the order A B, B A, A B, B A; each round 5 starts, one frame bench and one stream bench. Medians, range in brackets. The load average fell from 26 to 12 over the two runs, so the A/A row is the noise floor at that load.

| Run | Side | Start | Frame p95 | Stream CPU | Stream p95 | Peak RSS | Idle / 60 s | Hidden / 60 s |
| :- | :- | -: | -: | -: | -: | -: | -: | -: |
| A/A | A | 157 ms (142 to 836) | 1.04 ms | 2.65 s | 5.46 ms | 113.5 MB | 0.005 s (0.003 to 0.846) | 0.004 s |
| A/A | B | 262 ms (157 to 685) | 1.22 ms | 2.69 s | 5.56 ms | 112.3 MB | 0.004 s | 0.003 s |
| retention | on | 159 ms (146 to 498) | 1.06 ms | 2.48 s | 5.08 ms | 119.6 MB | 0.012 s (0.006 to 2.880) | 0.004 s |
| retention | off | 154 ms (135 to 520) | 0.91 ms | 2.85 s | 5.49 ms | 103.4 MB | 0.007 s | 0.004 s |

The A/A sides differ by 1% in stream CPU and 2% in stream p95; retention off costs 15% more stream CPU and 8% more p95, so the M2 check passes and retention stays on. The frame bench forces full frames (`Window::refresh`), so retention cannot help it. Stream p95 and RSS now have budgets of the measured value plus 10% (see "Budgets"). Start meets 175 ms in the median at a load of 12; at 26 it does not, so read start only against an A/A run.

Idle CPU has rare outliers with retention on: 3 of 24 plain `--bench-streams` runs measured 0.6 to 3.5 s per 60 s, mostly user time in ADE (up to 0.57 s and 800 page faults in the 10 s window), while the other 21 stay at 0.005 to 0.022 s. Not the cause: auto titles (bench sessions have titles, so none starts) and the paced reveal (it drains in under a second). Activating Finder in the idle window left 3 runs at 0.008 to 0.011 s, though the script did not confirm that ADE lost focus. Two `sample` runs during the idle window caught no busy thread, so the work is shorter than the sampling gap. Open: catch it with a per-frame log of which views render.

### M4, measured 2026-12-08

`scripts/size.sh` on the Studio: binary 13.41 MB, zip 6.18 MB, 417 crates; `HEAD` before M4 measured 12.25 MB, 5.67 MB, 404 crates the same hour. M4 adds 1.16 MB: `libghostty-vt` (`ReleaseSmall`, the probe's rev `89a9fb1`) and `portable-pty` are the 0.78 MB in "The parts added to the window", the terminal code the other 0.38 MB. After the port onto `main` at `ffec101` (M3, M5, M6, M8): binary 15.14 MB, zip 8.14 MB, 432 crates, against 14.06 MB, 7.67 MB, 419 crates for that `main`, so M4 adds 1.08 MB, 0.47 MB and 13 crates. The binary has no limit since #305.

Frame benches on the Studio's 60 Hz display (one frame is 16.7 ms), screen unlocked, release profile `s`, three runs each. The bench activates its window: gpui-fast draws an inactive window at 30 Hz. Load average 4.7 to 8.5 during the runs below, from other jobs and a screen-sharing session; an earlier set the same day at load 2.7 to 3.8 gave terminal p95 4.34 to 4.48 ms, the number the budget uses.

| Bench | p50 | p95 | p99 | max |
| :- | -: | -: | -: | -: |
| `ade --bench-terminal`: frame time while a terminal prints 10.0 MB/s, 500 frames | 2.39 to 2.76 ms | 2.91 to 3.83 ms | 3.25 to 4.39 ms | 5.23 to 5.62 ms |
| `ade --bench-echo`, native key (`NSApplication::sendEvent`): key to the end of `present()` for the frame with its echo, idle `cat`, 1,000 keys | 3.05 to 4.88 ms | 4.65 to 7.37 ms | 5.62 to 8.19 ms | 17.23 to 57.08 ms |
| `ade --bench-echo`, `dispatch_keystroke`: the same, 1,000 keys | 10.47 to 12.08 ms | 18.72 to 21.51 ms | 19.86 to 30.00 ms | 21.59 to 47.71 ms |
| `ade --bench-echo`: time in the key handler, 200 keys into a program that does not echo (`stty -echo`) | 2.36 to 2.60 ms | 3.31 to 4.53 ms | 4.64 to 5.49 ms | 4.86 to 5.73 ms |
| `ade --bench-echo`: time in the key handler, 200 keys into a program that has exited, so no wait | 0.07 to 0.10 ms | 1.95 to 2.54 ms | 2.19 to 3.52 ms | 3.01 to 5.97 ms |

The echo passes its budget of one frame on the native key path, the one a real key press takes: p95 4.65 to 7.37 ms against 16.7 ms. A key waits up to 2 ms (`ECHO_WAIT`) for the PTY echo before its handler returns, so gpui-fast's draw right after a native key press (`draw_after_input`) already holds the echo. Without the wait, the echo arrived about 0.5 ms after that draw and waited for the next display tick: p95 20.1 to 21.8 ms. `dispatch_keystroke` skips that draw, so its numbers stay at the display tick. A key into a program that does not echo pays the full wait: 2.3 to 2.5 ms more at p50 than a key with no wait, the 2 ms limit plus the condition variable waking late. Paste, mouse reports and an exited program do not wait. Without the wait, one traced run split the dispatch path at p50 and p95: key to the PTY write 0.37 and 1.14 ms, write to the bytes read back 0.03 and 0.78 ms, read to the view's notify 0.14 and 0.33 ms (the 5 ms throttle only waits after a chunk), notify to the next display tick 7.53 and 15.50 ms, tick to the terminal's render 1.93 and 2.75 ms, render to the end of `present()` 3.15 and 4.53 ms.

Rerun after the port onto M2, same benches and display, window active, screen unlocked, three runs each, load average 19 to 28 from other sessions' builds:

| Bench | p50 | p95 | p99 | max |
| :- | -: | -: | -: | -: |
| `ade --bench-terminal` | 2.75 to 2.95 ms | 3.72 to 5.57 ms | 4.17 to 7.74 ms | 5.79 to 11.83 ms |
| `ade --bench-echo`, native key | 3.17 to 3.21 ms | 4.14 to 4.75 ms | 8.05 to 20.50 ms | 23.76 to 51.58 ms |
| `ade --bench-echo`, `dispatch_keystroke` | 10.87 to 11.82 ms | 18.95 to 19.97 ms | 20.24 to 24.68 ms | 22.85 to 692.73 ms |
| `ade --bench-echo`, no echo | 2.32 to 2.58 ms | 4.59 to 6.05 ms | 5.47 to 11.36 ms | 5.84 to 13.51 ms |
| `ade --bench-echo`, program exited | 0.06 to 0.08 ms | 1.78 to 2.43 ms | 3.18 to 3.23 ms | 3.41 to 6.92 ms |

The echo still passes its one-frame budget on the native key path. Terminal p95 went over the 4.9 ms budget in one run of three (5.57 ms) at three to four times the load of the runs that set it; whether M2 moved it is not known until a rerun on an idle Studio. `scripts/size.sh` after the port: binary 13.66 MB, zip 6.29 MB, 417 crates; M2 alone measured 12.46 MB.

Rerun on a BetterDisplay virtual screen, 1920 x 1200 HiDPI at 60 Hz, the window placed there with `ADE_DISPLAY=<display id>`, active, screen unlocked, three runs each. The 1-minute load at each start was 1.82 to 2.37 for the terminal runs and 1.72 to 2.00 for the echo runs; another session's debug ADE window (ade-m3) was open during all three terminal runs, and other sessions' `cargo test` ran during parts of the echo runs:

| Bench | p50 | p95 | p99 | max |
| :- | -: | -: | -: | -: |
| `ade --bench-terminal` | 2.50 to 2.88 ms | 3.97 to 4.16 ms | 4.35 to 5.06 ms | 5.13 to 7.66 ms |
| `ade --bench-echo`, native key | 3.05 to 4.23 ms | 3.95 to 5.61 ms | 5.16 to 6.04 ms | 14.03 to 53.07 ms |
| `ade --bench-echo`, `dispatch_keystroke` | 10.40 to 11.39 ms | 19.18 to 19.37 ms | 20.34 to 21.07 ms | 23.03 to 40.58 ms |
| `ade --bench-echo`, no echo | 2.34 to 2.59 ms | 5.23 to 5.61 ms | 6.18 to 6.58 ms | 7.02 to 8.25 ms |
| `ade --bench-echo`, program exited | 0.06 to 0.08 ms | 1.87 to 3.44 ms | 3.50 to 4.05 ms | 4.37 to 9.15 ms |

Clean rerun on the same virtual screen after the text-input fix below, no other ADE window open and no other session's `ade` process running, each run gated on a minute of 1-minute load under 3; the load at each start was 1.13 to 2.05. Three builds side by side, three runs each at 60 Hz: `fixed` is this tree, `keypath` is this tree with the input handler off (plain text on the key path, as before the fix), `preport` is M4 before the port onto M2. At 120 Hz (mode 1920 x 1200 HiDPI 120 Hz, one frame is 8.3 ms) one run each:

| Bench | Build, rate | p50 | p95 | p99 | max |
| :- | :- | -: | -: | -: | -: |
| `ade --bench-terminal` | fixed, 60 Hz | 2.85 to 2.92 ms | 3.95 to 4.30 ms | 4.46 to 5.05 ms | 6.66 to 7.09 ms |
| `ade --bench-terminal` | keypath, 60 Hz | 2.83 to 2.89 ms | 4.04 to 4.16 ms | 4.53 to 4.88 ms | 4.80 to 6.85 ms |
| `ade --bench-terminal` | preport, 60 Hz | 2.42 to 2.54 ms | 3.80 to 3.81 ms | 4.03 to 4.44 ms | 5.09 to 8.14 ms |
| `ade --bench-terminal` | fixed, 120 Hz | 2.85 ms | 4.16 ms | 4.82 ms | 8.19 ms |
| `ade --bench-echo`, native key | fixed, 60 Hz | 4.53 to 4.62 ms | 5.71 to 5.78 ms | 6.09 to 6.23 ms | 6.65 to 21.42 ms |
| `ade --bench-echo`, native key | keypath, 60 Hz | 4.41 to 4.47 ms | 5.60 to 5.64 ms | 5.93 to 6.14 ms | 7.79 to 15.61 ms |
| `ade --bench-echo`, native key | fixed, 120 Hz | 4.44 ms | 5.67 ms | 6.02 ms | 14.07 ms |
| `ade --bench-echo`, native key | keypath, 120 Hz | 4.36 ms | 5.53 ms | 5.74 ms | 6.59 ms |
| `ade --bench-echo`, `dispatch_keystroke` | fixed, 60 Hz | 10.33 to 10.92 ms | 19.12 to 19.28 ms | 19.88 to 20.07 ms | 20.87 to 21.98 ms |
| `ade --bench-echo`, `dispatch_keystroke` | fixed, 120 Hz | 8.41 ms | 12.61 ms | 13.34 ms | 16.62 ms |
| `ade --bench-echo`, no echo | fixed, 60 Hz | 2.60 to 2.62 ms | 5.05 to 5.54 ms | 6.13 to 7.28 ms | 6.70 to 7.79 ms |
| `ade --bench-echo`, no echo | fixed, 120 Hz | 2.63 ms | 2.78 ms | 2.88 ms | 3.11 ms |
| `ade --bench-echo`, program exited | fixed, 60 Hz | 0.07 to 0.11 ms | 3.21 to 3.53 ms | 4.26 to 5.25 ms | 5.60 to 8.53 ms |
| `ade --bench-echo`, program exited | fixed, 120 Hz | 0.10 ms | 0.28 ms | 0.45 ms | 0.79 ms |

Terminal p95 holds the 4.9 ms budget in all nine 60 Hz runs and at 120 Hz. The port onto M2 costs 0.3 to 0.4 ms at p50 and 0.15 to 0.5 ms at p95 against `preport` in the same window; the input handler costs nothing measurable (`fixed` against `keypath`). Single runs do cross 4.9 ms at load just under 3: an earlier gated set gave `fixed` 4.96 to 5.24 ms, and one A/B triple at load 2.3 to 2.6 gave `fixed` 3.94 ms, `keypath` 5.03 ms and `preport` 4.67 ms. The pre-port build moves with load the same way, but no run of it crossed 4.9 ms, so whether the port makes those crossings more likely is not settled by six pre-port runs. The native-key echo passes one frame at both rates, 5.7 ms against 16.7 and 8.3 ms, and the input handler adds under 0.15 ms to it. `dispatch_keystroke` waits for the next display tick, 12.6 ms at 120 Hz, over one frame; it skips gpui-fast's draw after input, so a real key press does not take that path.

A bench counts only with no build or test running on the Studio (no `cargo`, `rustc` or other `ade` besides the bench) and a 1-minute load under 2.5 (`sysctl -n vm.loadavg`; the Studio's background holds 1.2 to 1.8), with the load written next to the result: results under load are not comparable.

After the port onto `main` at `ffec101`, the same screen and window size, load 1.3 to 2.1, one run each: `--bench-terminal` p50 5.08 to 5.15 ms, p95 5.28 to 5.77 ms against 2.51 to 2.87 ms and 3.68 to 4.06 ms for the M4 build before the port. The terminal is not the cause: `--bench-frames`, the window with no terminal, measured p50 5.31 ms on `main` itself (with only `ADE_DISPLAY` added) and 5.35 ms on the port, against 0.93 ms for the M4 build on `020c8ff`, so a full frame of the window on `main` costs about 4.4 ms more since M2. Under the rule above (no build, load 1.76): `--bench-terminal` on the port p50 5.07 ms, p95 5.31 ms, p99 5.58 ms, max 14.49 ms, over the 4.9 ms budget, which stays; the fix belongs to the window's frame cost on `main`, not to the terminal. Found and fixed on the way: the tab strip redrew on every output, which also redrew the window, as `with_drawer` reads the panel; now only a new title or activity dot does. The native-key echo went from p50 11.19 ms and p95 12.76 ms to 3.65 ms and 4.64 ms with it.

The 4.4 ms came from #302 (`b0c24d9`), which put gpui-kit's `SpeechButton` in the composer: it calls `SFSpeechRecognizer::authorizationStatus`, a synchronous XPC call to `tccd`, on every render, 71% of a frame in `sample`. The composer now remembers the answer (`Remembered` in `ade/src/ui/composer.rs`) and asks again when the window activates or a recording starts or fails: `--bench-frames` p50 5.30 ms to 1.01 ms (M2: 0.90 ms), load 1.6 to 2.4. The upstream fix is a cached status in gpui-component's macOS `PlatformRecognizer`; then `Remembered` goes.

Rerun on `main` after #314 (`13cf9c3`), release, the same virtual screen at 60 Hz, three rounds of terminal, streams, frames and echo, each start gated on the rule above, load 0.94 to 2.31 at the starts: `--bench-terminal` p50 3.03 to 3.34 ms, p95 4.37 to 4.71 ms, under the 4.9 ms budget again in all three; `--bench-frames` p50 1.04 to 1.05 ms, p95 1.08 to 1.09 ms; `--bench-streams` p50 4.74 to 5.08 ms, p95 6.39 to 6.56 ms, over its 6.1 ms budget in all three, stream CPU 4.89 to 5.10 s against 2.65 s at M2's close, peak RSS 125.9 to 128.5 MB, idle 0.008 to 0.010 s and hidden 0.004 s per 60 s; native-key echo p50 4.22 to 4.58 ms, p95 5.20 to 5.70 ms, `dispatch_keystroke` p95 18.45 to 19.03 ms. Single runs of the plain bench, not `scripts/bench.sh` medians; what moved the stream cost since M2 is not measured.

Stream CPU after that fix, 2026-12-09, `ade-streams` virtual screen, load 1.1 to 2.3: the first-parent bisect moves it only at #314 (`89e721c` 2.5 s, `13cf9c3` 4.9 s), yet `13cf9c3` runs fewer cycles than `118f9be` (5.7 against 6.7 G, both about 14.5 G instructions, 99% on P cores) at 1.6 instead of 2.7 GHz, likely because the per-render `tccd` call had kept the P cluster clocked up, and the same binary measured 4.9 s and p95 6.3 ms in one hour and 2.9 to 3.6 s and p95 3.5 to 3.8 ms in the next (`118f9be` 2.0 to 2.4 s, 6.8 to 7.2 ms). So no code does more work per streamed event; the stream line now prints `G cycles` (`proc_pid_rusage`) and `scripts/bench.sh` reports them as `stream_gcycles`, which the CPU budget should read instead of seconds.

Stream bench against M2 for #332, 2026-12-09, the Studio's own display, release, every start gated by `scripts/bench.sh` on the bench rule (it now waits for it before each run and prints the load). `scripts/bench.sh` A/B, 4 rounds, `118f9be` with the cycle counter from #316 against `main` at `16e5f56`, load 1.98 to 2.46 at the starts: stream cycles 6.56 against 9.39 G (5.80 to 6.66 and 9.10 to 9.55), p95 6.86 against 10.40 ms, CPU 2.21 against 6.15 s, RSS 116 against 129 MB. Then one plain `--bench-streams` per first-parent commit since #316, load 1.71 to 2.47: 6.88, 6.98, 6.97 and 6.93 G for `15f21ec` to `7e658ab`, 7.68, 7.96 and 7.89 G for `6a0458d`, `ef8da36` and `e5900dd` (one hour), 6.83, 6.82, 6.74 and 6.83 G for `a664074`, `1653811` and `16e5f56` twice (the next). Then `16e5f56` and the M2 build interleaved, from `ade/` and from `~`, plain and after the start and frame benches as `scripts/bench.sh` runs them, load 2.16 to 2.49: `16e5f56` 5.89 to 6.86 G, p95 6.52 to 6.84 ms; M2 6.41 to 6.48 G, p95 7.38 to 7.42 ms. No commit moves the cycles for good: `main` does the same work per stream as M2, and its p95 is lower than M2's in the same window. The working directory and the benches run first change nothing. The A/B's 9.4 G for `main` did not come back in 6 later runs of the same source; its cause is open. M2's own build now measures p95 6.64 to 7.42 ms, over the 6.1 ms it set at M2, so that budget measured the Studio of that day (load 12 to 26, the P cluster held up by the per-render `tccd` call), not the code. "Budgets" now holds stream p95 at 7.5 ms, `main`'s 6.84 ms plus 10%, and adds stream cycles at 7.6 G, which do not move with the clock.

`vim` and `codex` 0.174.0 by hand in the terminal drawer, through `cua-driver`: keys (letters, shift, ctrl, option-left, arrows, backspace, escape), vim insert, motions and visual selection, mouse click and wheel into vim with `mouse=a`, drag in codex reaching codex's own selection, drawer resize redrawing both, shift-drag selection plus `cmd-c` into the clipboard (checked with `pbpaste`), and codex's own copy. All passed. Keys that carry their text as a Unicode string on key code 0, the way `cua-driver type_text` sends them, all typed `a` in the terminal while the composer got the right text: the terminal read `key_char`, which gpui-fast builds from the key code, and had no input handler, so IME composition and dead keys did not reach it either. Fixed: plain text now goes through the terminal's input handler, which writes what the input method commits as UTF-8 and paints what it composes at the cursor; keys with control, arrows and held keys keep the key path. A test commits `ąę`, a dead-key `´` then `é`, and a typed `ż` into `cat` and reads them back. `cmd-q` quits; ADE has no menu bar, so it had no quit key. After the fix, `type_text` of `echo żółć ąę Hello.` into fish echoed it back unchanged, `echo yZx` on the key path still typed and ran, and `cmd-q` closed ADE.

### Terminal RSS, measured 2026-12-09

`ade --bench-rss` (#333): 8 sessions, each in its own worktree, each with two terminals in the drawer running `cat` and kept on disk as a shell's are. Each terminal is drawn once to size it to the drawer, then takes 6,000 lines of colored compiler output (5,207 lines kept, screen included). Then every terminal but the one on screen drops its `libghostty-vt` state (one second stands in for the 10 minutes), and the first session is shown again, which parses its terminal back from disk on a thread of its own. Release, the Studio's Dell display at 120 Hz (the BetterDisplay virtual screen was gone), three runs, `scripts/bench.sh` gate: no `cargo`, `rustc` or other `ade`, load 1.42 to 1.58 at the starts.

| State | RSS |
| :- | -: |
| Before the terminals, no session events | 92.3 to 92.5 MB |
| Peak, all 16 terminals parsed | 203.5 to 203.8 MB |
| Resident, 15 dropped, the one on screen parsed | 114.1 to 114.5 MB |
| Resident, the first session shown again (its shown terminal parsed back) | 120.6 to 120.9 MB |

16 parsed terminals hold 111 MB, about 7 MB each, and break the 200 MB target of Risks 8, so the drop ships (`HIDDEN_LIMIT` in `ade/src/terminal.rs`). A dropped terminal frees its memory at once and keeps a stand-in state with a page of scrollback that still answers the program. Parsing 5,207 lines back took 23.2 to 24.1 ms from the switch, including the wait for the frame that shows it, against the 33 ms estimate. Not covered: all 16 still peak at 204 MB when they fill within 10 minutes of each other, and the bench sessions have no events, so the 132 MB session budget comes on top of the 28 MB the shown pair adds.

### M7, closed 2026-12-11

The M7 check on `2853610`, the Studio: `cargo nextest run` of `a_command_rebound_in_keybindings_json_runs_on_the_new_key_and_not_the_old`, `a_notification_click_after_its_session_moved_still_focuses_that_session`, `a_layout_saved_while_the_chat_is_popped_out_has_the_chat_in_the_center_after_a_restart` and `a_lane_comes_back_after_a_restart_with_its_session`: 4 passed. `scripts/size.sh`: binary 19.24 MB, zip 9.86 MB, crates 439 of 540.

### M9, measured 2026-12-10

`scripts/bench.sh 2fee688 9f56bbd` (#414): A is `main` before M9, B is M9 merged. Release, the Studio, 4 rounds of A B then B A. The Studio was busy with other sessions: the rounds started at loads of 1.46 to 2.43, which is under the 2.5 gate, but the 5- and 15-minute loads stayed at 3 to 7, so every range is wide. `ade --bench-crew` is new in M9: a coordinator gives two crew sessions one task each, both crew sessions stream as the stream bench's sessions do, and the coordinator reads both reports. Builds before M9 have no `--bench-crew`, so A has no crew row.

| Metric | A median | B median | A range | B range |
| :- | -: | -: | -: | -: |
| Start | 369.5 ms | 377.2 ms | 254.7 to 903.1 | 242.4 to 847.1 |
| Frame p95 | 1.449 ms | 1.431 ms | 1.292 to 1.509 | 1.297 to 1.724 |
| Stream CPU (#332) | 4.38 s | 3.50 s | 3.41 to 5.88 | 1.64 to 5.24 |
| Stream frame p95 | 9.73 ms | 6.46 ms | 7.88 to 18.15 | 2.44 to 10.44 |
| Stream peak RSS | 134.3 MB | 120.3 MB | 131.0 to 139.0 | 108.9 to 137.8 |
| Idle CPU per 60 s | 0.009 s | 0.284 s | 0.004 to 0.021 | 0.004 to 4.854 |
| Hidden CPU per 60 s | 0.004 s | 0.005 s | 0.003 to 0.005 | 0.002 to 0.006 |
| Terminals peak RSS (#333) | 179.3 MB | 178.6 MB | 176.4 to 180.1 | 176.5 to 180.4 |
| Terminals shown RSS | 122.0 MB | 121.3 MB | 119.5 to 123.2 | 115.0 to 123.1 |
| Crew of 2: CPU | | 9.70 s | | 4.21 to 10.59 |
| Crew of 2: peak RSS | | 147.9 MB | | 145.4 to 149.3 |
| Crew of 2: idle CPU per 60 s | | 0.013 s | | 0.002 to 0.016 |

M9 merged and unused costs nothing measurable: start, frames, streams and terminal memory stay inside A's ranges. Idle CPU in this run was B 0.284 s against A 0.009 s, one B round at 4.85 s; the rerun below shows that was the busy machine, not M9. A coordinator with two crew sessions peaks at 148 MB, inside the 200 MB target of Risks 8, and idles at 0.013 s CPU per 60 s.

Rerun of the same refs, 6 rounds, after M10's bench left the Studio, each round started at a load of 2.20 to 2.48: idle CPU per 60 s A 0.010 s (0.008 to 0.020), B 0.0105 s (0.008 to 0.022); hidden A 0.005 s, B 0.0055 s. The ranges overlap, so M9 adds no idle cost. In the same run start was A 268.2 ms against B 258.6 ms, frame p95 A 1.68 ms against B 1.55 ms, and stream CPU A 4.69 s against B 5.16 s with overlapping ranges (3.89 to 5.74 against 4.25 to 5.74). The crew of two used 13.85 s CPU and peaked at 145.1 MB.

### M10, measured 2026-12-10

`scripts/bench.sh c529f1b <M10>` (#415): A is `main` before M10, B is the M10 branch. Release, the Studio, 4 rounds of A B then B A, each round started at a load of 1.38 to 2.49 while another session's idle bench shared the machine. A first run hung in round 4: the Studio's display slept after 10 minutes, the window stopped drawing and `--bench-streams` waited for frames that never came. The rerun held the display awake with `caffeinate -d`.

| Metric | A median | B median | A range | B range |
| :- | -: | -: | -: | -: |
| Start | 264.7 ms | 270.0 ms | 231.6 to 840.0 | 229.7 to 738.7 |
| Frame p95 | 1.560 ms | 2.075 ms | 1.330 to 1.746 | 2.067 to 2.089 |
| Stream CPU | 4.39 s | 4.16 s | 0.86 to 5.11 | 3.97 to 4.37 |
| Stream frame p95 | 11.98 ms | 8.94 ms | 3.41 to 15.21 | 5.96 to 11.84 |
| Stream peak RSS | 132.9 MB | 132.4 MB | 114.3 to 134.6 | 131.4 to 133.6 |
| Idle CPU per 60 s | 0.015 s | 0.010 s | 0.008 to 3.799 | 0.008 to 0.013 |
| Hidden CPU per 60 s | 0.006 s | 0.005 s | 0.004 to 9.481 | 0.005 to 0.006 |
| Terminals peak RSS | 176.9 MB | 176.9 MB | 176.3 to 177.1 | 176.1 to 177.7 |
| Terminals shown RSS | 119.6 MB | 119.6 MB | 119.0 to 123.6 | 118.8 to 120.3 |

Frame p95 put all four B rounds above A's highest, so `--bench-frames` ran again alone, A and B alternating four times on a quieter Studio: A 1.32 to 1.61 ms, B 1.34 to 1.60 ms, p50 A 1.25 to 1.28 ms and B 1.29 to 1.30 ms. The 2.07 ms rounds were the shared machine. B's p50 stays 0.01 to 0.05 ms higher; after these runs the sidebar reads its settings once per render instead of once per row, not measured again. The rest of M10 merged and unused stays inside A's ranges, and the idle check passes.

With 5 open watches and one schedule, release ADE idles at 0.02 to 0.04 s CPU per 60 s and 95 to 96 MB RSS, against 0 to 0.01 s and 94 MB with none, three rounds each after 30 s to settle. Each watch polls once a minute in a `gh pr view` child, outside those numbers: 0.56 to 0.91 s wall, 0.09 s CPU and 47 MB peak per poll, so 5 watches add about 0.45 s CPU a minute in `gh`.

### M13, measured 2026-12-11

`ade --bench-attach` (#416) on 2e818d5 plus the bench, release `ade` and `agent`, the Studio's own display, three rounds, at a load of 7.0 while other sessions built. The bench starts `agent serve` in an empty directory and attaches the window for events (ADR 0006), attaches again to the same server, then idles 10 s after 12 s to settle with the window attached.

| Metric | Rounds |
| :- | -: |
| Attach to a new server, to its session line | 95.4, 406.2, 465.4 ms |
| Attach to a running server, to its session line | 0.3, 0.4, 0.8 ms |
| Window idle CPU per 60 s, attached | 0.005, 0.005, 0.006 s |
| Window resident, attached | 98.4, 99.0, 99.1 MB |
| Server resident, idle session | 28.3, 29.2, 29.8 MB |
| Start | 256.9 to 275.2 ms, 5 runs |
| Frame p95 | 1.694, 1.946, 2.032 ms |

An attach costs nothing measurable once the server runs: the replay of an empty session is one line. A new server's attach is the server's own startup, which varied 5-fold here; why is not measured. Attached idle is below M10's B range (0.008 to 0.013 s), start inside M10's ranges, and frame p95 near M10's shared-machine rounds; with the load at 7 the frame numbers say no more than that. The server's memory is per session: the window plus one attached idle session is about 128 MB, inside the 200 MB target of Risks 8. Not measured: a long session's in-memory events, which ADR 0006 settled 2 left uncapped until this measurement; the replay of a 1,000-turn session is the next bench to add if a window ever waits on one.
### Linux, measured 2026-12-11

#412, `main` at bd1c1f0 plus the `x11` kit feature, `cargo build --release --locked` in a `rust:bookworm` container (aarch64) on the Studio, the macOS profile (opt-level s, fat LTO, strip). The window draws through gpui's wgpu renderer; under Xvfb that is Mesa's software Vulkan (lavapipe).

| Metric | aarch64, container | x86_64, CI run 48775060270 |
| :- | -: | -: |
| Binary, stripped | 31,668,200 bytes, 30.20 MB | 33.74 MB |
| gzip -9 of the binary | 13,863,765 bytes, 13.22 MB | 13.82 MB |
| `ade --bench-start` under `xvfb-run` | 300.0 ms | 3,510.0 ms |

One run each, to the 10 ms clock tick of `/proc/self/stat`.

The binary is 2.4 times the macOS one: it links wgpu and naga, Wayland and X11 together, where macOS draws through Metal; the split per part is not measured. The CI job `linux` in `.github/workflows/ade.yml` builds on x86_64 (`ubuntu-24.04`), prints both sizes in its summary and fails when no first frame comes within 120 s. Start under Xvfb on a software renderer says the window opens, not how fast it opens on a desktop.

### Windows, measured 2026-12-12

#480, the `windows-window` job of `.github/workflows/ade.yml` (`windows-latest`, x86_64 MSVC, Zig 0.17.1 for Ghostty's VT library at the same rev `89a9fb1`), `cargo build --release --locked` with the macOS profile, CI run 48911905707.

| Metric | x86_64 |
| :- | -: |
| `ade.exe`, stripped | 23.17 MB |
| zip -9 of the exe (7-Zip) | 9.54 MB |
| `ade --bench-start` on the runner's desktop | 507.9 ms |

The exe is a third smaller than the Linux binary: gpui draws through Direct3D 11 (`gpui-fast-d3d11`) with precompiled shaders, so neither wgpu nor naga is linked. The release asset `Agent-windows-x86_64.zip` adds `VERSION` and the 64-byte `ade.sig` to this zip (`scripts/package-windows.sh`).

One start run, to `GetProcessTimes`' creation time, on a GitHub runner, which has no GPU; like Xvfb on Linux it says the window opens, not how fast. The exe needs a manifest, which gpui-fast links in since 0.1.24: without Common Controls 6 the loader stops at `comctl32!TaskDialogIndirect` (`STATUS_ENTRYPOINT_NOT_FOUND`, exit 127 in bash).

### M14, measured 2026-12-11

`scripts/size.sh` on 586e3ea (A, before M14) and the M14 branch (B: browser tab on `gpui-webview` 0.13.0 with `wry` 0.57, design mode, HTML render rows, window snap shot through `objc2-core-graphics` and `objc2-application-services`, image annotation; `speech` was already on in A): binary 19.12 to 19.43 MB (+0.31 MB), zip 9.80 to 9.93 MB, crate count under the 540 limit.

`scripts/bench.sh 586e3ea <M14>`, release, the Studio with its screen locked, stopped after round 3 of A: other sessions held the load above 2.5 for an hour, so A has 3 runs and B 2. No browser tab is open in any bench, so no web view exists.

| Metric | A runs | B runs |
| :- | -: | -: |
| Stream peak RSS | 112.8, 130.3, 132.6 MB | 124.5, 132.2 MB |
| Idle CPU per 60 s | 0.009, 0.010, 0.356 s | 0.010, 0.017 s |
| Hidden CPU per 60 s | 0.002, 0.004, 0.006 s | 0.004, 0.007 s |
| Terminals peak RSS | 176.6, 176.8, 177.1 MB | 175.8, 175.8 MB |
| Terminals shown RSS | 118.5, 119.0, 119.9 MB | 118.2, 119.0 MB |
| Crew of 2: peak RSS | 137.7, 141.0, 141.3 MB | 141.4, 144.0 MB |
| Crew of 2: idle CPU per 60 s | 0.006, 0.008, 0.009 s | 0.014, 0.016 s |
| Frame p95 | 1.480, 1.522, 1.583 ms | 1.411, 1.495 ms |

RSS sits inside A's ranges except the crew's 144.0 MB, 2.7 MB over A's highest. Idle CPU right after a turn is up to 0.007 s per 60 s higher, most likely the local-server scan (not measured apart): a turn end starts the local-server scan, up to three `lsof` runs at 0, 2 and 6 s (10 to 85 ms each, in the child), and the idle window opens at the turn end. A window with no events runs no scan, so its idle CPU does not change.

M14 state: built. Local pages load from `adefile://localhost/<path>`, not `file://`: wry drops a `window.ipc` message from a page whose URL `http::Uri` cannot parse, so design mode heard nothing from a `file:///` page. The scheme serves only the opened file's folder. The newest HTML render stays in a 320 by 240 corner player once its row scrolls above the view. Read aloud runs `say` (the same system voices) instead of `AVSpeechSynthesizer`, so no objc2 delegate is written. Not built: the MCP Apps host bridge. An app frame shows its HTML but cannot call tools: the agent, not ADE, holds the MCP connection, and ACP has no request that calls a tool for the client.

### Start and stream profiles, measured 2026-12-11

`main` at 9a44d09, release, the Studio's own display, load 3 to 30 from other sessions' builds, so only the shares count.

`--bench-start`, 11 runs with timestamps from `proc_pidinfo` at each step: 233 to 265 ms after the first run. Process start to `main` 11 to 18 ms; `gpui_kit::application()` 47 to 66 ms; the dock icon, `term::init` and the kit's `init` 17 ms; `open_window` to the build closure 41 to 43 ms; `Ade::new` 4 to 6 ms; first render to the next frame tick 93 to 112 ms. Time Profiler, 3 runs, main thread on CPU about 135 ms per start: `MacKeyboardLayout::new` 10 ms and the power observers 9 ms in gpui's platform, the `NSWindow` and the Metal renderer 37 ms, the first frame 20 ms (glyphs 5 ms, SVG icons 3 ms), the dock icon 13 ms. The dock icon is set only for a bare `target/*/ade`, so the bench pays it and the bundle does not. ADE's own code is about 25 ms of a start; the rest is gpui, AppKit and the wait for the first frame tick, which the 175 ms budget does not leave room for.

`--bench-streams`, Time Profiler: main thread 3,011 samples, frames 60%. Per streamed batch the sidebar's row observer took 3.1%: `Session::status` scanned every record for an open decision gate, twice per batch with `doing`, so the cost grew with the session. The gate is now folded into `Turn`; after the change the observer took 1.5%, all of it the `stat` of `folder_missing`. The observer now checks the folder only when the status, title or current step changes: `folder_missing` fell from 52 of 3,539 samples to 6 of 2,803. Other shares: the sidebar renders and lays out every frame for its spinners (12%), the composer and title bar are laid out every frame (4% each), `Log::append` writes on the main thread (4.6%).

Tried and dropped: the kit's spinner swapped for an SVG with `with_timed_transformation`, so the scene turns it without rendering the sidebar. It does stop the sidebar renders (a test proved it), but the stream bench measured 12.24 G cycles and 350 MB peak RSS against 8.25 G and 125 MB for `main` in the same hour; the RSS rose 200 MB late in the stream and fell back over the idle phase. Cause in gpui-fast 0.1.22 not found. Also dropped: each row's spinner as a view the sidebar owns. The sidebar is no longer notified (a test proved it), but gpui-fast marks the views around a notified view dirty, so `render<Sidebar>` stayed at 54 samples against 52.

A/B of `main` against the gate, the folder check and the spinner views together, 6 rounds of A B and B A at a load of 4 to 22: stream cycles 8.60 against 8.73 G (6.60 to 10.14 and 7.22 to 9.73), stream CPU 3.55 against 3.26 s, p95 7.86 against 7.72 ms, peak RSS 129.4 against 131.1 MB. The ranges overlap: at that load the bench does not resolve a gain of this size, and it shows no regression.

### The parts added to the window

Probe: a command-line binary that links one part at a time; the cost is the difference to the empty binary (0.289 MB). Source in `~/.cache/ade-probe2`.

| Part | Adds to the binary |
| :- | -: |
| Own append-only log store (std only) | 0.02 MB |
| `redb 5.0.1` | 0.44 MB |
| `rusqlite 0.43.0`, bundled SQLite | 1.07 MB |
| `portable-pty 0.9` | 0.08 MB |
| `libghostty-vt`, Zig `ReleaseSmall`, no kitty graphics | 0.70 MB |
| `libghostty-vt`, Zig `ReleaseFast`, no kitty graphics | 1.06 MB |
| kit `speech` with its mic button in the composer, measured on `ade` itself (13,197,136 to 13,314,672 bytes) | 0.11 MB |
| kit `syntect` with bat's full set of 199 syntaxes, which the feature hardwires, measured on `ade` itself (13,480,368 to 14,653,392 bytes) | 1.12 MB |
| `syntect 5.3` with a reduced set of 29 syntaxes from 18 Sublime packages (a 123 KB dump), one parse from `main`, measured on `ade` itself (to 13,811,200 bytes) | 0.32 MB |
| `syntect 5.3` as shipped in M11 (#375): bat's set from `two-face` with all but 32 syntaxes emptied at build time (a 313 KB dump), highlighting the diff, measured on `ade` itself (19,025,008 to 19,520,992 bytes, 2026-12-11) | 0.47 MB |
| kit editor (`Editor` on an `EditorState` with `language("rust")`) in the window, no highlighter, measured on `ade` itself (to 13,513,520 bytes); `Input` already links most of it | 0.03 MB |
| `wry 0.58` child webview (system WKWebView) in the window, measured on `ade` itself (to 13,581,888 bytes); the kit has no `webview` feature at 0.13.0 | 0.10 MB |
| `rusqlite 0.43.0`, bundled SQLite, one in-memory query, measured on `ade` itself (to 14,566,256 bytes) | 1.04 MB |

The `ade` rows from 13,480,368 bytes were measured on d50d577 (`speech` on), one release build per part on the Studio, 2026-12-08. Wasm probe of the thread view (`MessageScroller` of markdown `TextView` rows, `Input`, `Button`, `Alert`, `Clipboard`, context menu) on the kit's web target with `gpui-fast`: 14.83 MB `.wasm` after `wasm-bindgen 0.2.130`, 4.98 MB gzip, 3.37 MB brotli, without `wasm-opt`; icons load on demand. It builds; it was not run in a browser.

Store bench: 100,000 events of 512 bytes over 50 sessions, written in 1,000 batches of 100, made durable once at the end; then reopen and read one session of 2,000 events. Three runs each.

| Store | Write 100k | Reopen | Read 2,000 | On disk |
| :- | -: | -: | -: | -: |
| Own log, one file per session | 375 to 611 ms | 0.02 to 0.03 ms | 1.42 to 4.41 ms | 49.2 MB |
| redb | 418 to 561 ms | 2.86 to 4.37 ms | 0.65 to 0.69 ms | 136.0 MB |
| SQLite, WAL, `synchronous=NORMAL` | 494 to 536 ms | 0.43 to 0.46 ms | 0.45 to 0.46 ms | 58.1 MB |

Search across sessions (#409), 2026-12-11, release build on the Studio: `store::search_sessions` reads and parses every `sessions/<id>.log` for a word none holds, the worst case, over the same 100,000 events of 512 bytes in 50 sessions (55 MB on disk with the `Record` envelope), the reply chunks of each session joined into one text. Five runs: 73.2 to 74.2 ms, off the UI thread after the palette's 150 ms typing pause. Binary: no new crate, so no SQLite (+1.04 MB): the scan stays until a store holds about ten times this.

Terminal bench: 64 MB of colored compiler-style output through `Terminal::vt_write`, 120 x 40 cells. `ReleaseSmall`: 245 to 283 MB/s. `ReleaseFast`: 362 to 448 MB/s.

Sum before ADE's own code: 9.30 + 0.02 + 0.70 + 0.08 = 10.10 MB.

### What the others weigh

arm64 macOS download:

| App | Download | Stack |
| :- | -: | :- |
| Orca | 254 MB dmg | Electron 45, node-pty, Claude Agent SDK |
| T3 Code 0.1.14 | 224 MB dmg, 548 MB installed | Electron, Node server, SQLite |
| Paseo 0.20.0 | 204 MB dmg | Electron 44, Node daemon |
| Zeron | not measured | Rust, bundled SQLite, Loro, `alacritty_terminal` |
| ADE probe | 4.27 MB gzip, 9.30 MB installed | gpui-fast |

## Budgets

Each one is a check that fails in CI or in a bench. The table below held the gpui build up to v0.1.138 and is history. The Tauri build has its own table after it, from ADR 0008.

| Budget | Limit | How it is measured |
| :- | -: | :- |
| Binary, stripped, arm64 | no limit (12.70 MB on main, 2026-12-08) | `scripts/size.sh` prints it |
| Download (zip of the `.app`) | no limit (7.08 MB on main, 1.3 MB of it the icon's `Assets.car`) | same script |
| Process start to first frame | 175 ms on M1 Max (measured 147 to 159 ms in M0) | `ade --bench-start` prints the milliseconds and exits |
| Open a stored thread of 2,000 events, click to painted | one frame, 8.3 ms | store bench plus the frame bench |
| CPU with every session idle | under 0.1 s of CPU time per 60 s | `ps -o time=` before and after |
| Frame time while 8 sessions stream, p95 | 7.5 ms (6.1 ms until #332; M2's own build measures 6.64 to 7.42 ms on 2026-12-09, `main` 6.52 to 6.84 ms) | `scripts/bench.sh`, median over its rounds |
| CPU cycles while 8 sessions stream | 7.6 G (`main` 5.89 to 6.86 G on 2026-12-09, M2 5.80 to 6.66 G); seconds follow the P cores' clock, cycles do not | `scripts/bench.sh`, `stream_gcycles`, median over its rounds |
| Frame time while a terminal prints 10 MB/s, p95 | 4.9 ms (measured 4.48 ms in M4; 4.37 to 4.71 ms on main after #314) | `ade --bench-terminal` |
| Key to painted echo in an idle terminal, p95 | one frame: 16.7 ms on the 60 Hz Studio display (M4 measured 7.37 ms on the native key path; 5.20 to 5.70 ms on main after #314) | `ade --bench-echo`, native key line |
| RSS with 8 sessions of 2,000 events each | 132 MB (measured 112 to 120 MB in M2; 125.9 to 128.5 MB on main after #314), agent processes not counted | `scripts/bench.sh`, peak RSS, median over its rounds |
| RSS with 16 terminals of 5,000 lines (8 sessions x 2), hidden ones dropped, one session shown | 133 MB (measured 120.6 to 120.9 MB on #333), no session events | `ade --bench-rss`, resident after showing the first session again; `terms_shown_mb` in `scripts/bench.sh` |
| Binary, stripped, Linux | no limit (33.74 MB x86_64, 30.20 MB aarch64, 2026-12-11) | the `linux` job of `ade.yml` prints it, x86_64 |
| Binary, stripped, Windows | no limit (23.17 MB x86_64, zip 9.54 MB, 2026-12-12) | the `windows-window` job of `ade.yml` prints both |
| Crates in the graph | 540 | `cargo tree -e normal,build` in `scripts/size.sh`, fails above the limit |

The limits for frame and RSS are targets set before the first measurement. M2 and M4 replace each with the measured number plus 10% headroom; M0 did this for start, M2 for the stream frame time and RSS.

The binary and zip have no fixed ceiling since 2026-12-08: M3, M4 and M5 together pass the 14 MB and 8 MB limits (measured 13.87 MB and 7.58 MB with M4 and M5 alone), and the user lifted both. The goal stays: small for the number of features. A milestone that links a new part (SQLite, `syntect`, the editor, `webview`, `speech`) first measures it the way "The parts added to the window" does and writes the row there, so every megabyte has a named feature against it. A part whose cost is out of proportion to its use ships as a cargo feature that is off in the release build.

### Budgets for the Tauri build (ADR 0008)

The spike's numbers (#491, #495) on the Studio, 120 Hz, plus 10% headroom, as M0 and M2 did. Frames are `requestAnimationFrame` intervals in the page; RSS is summed over the app's process tree. The benches come with #497. The [window test migration checklist](ade-tauri-window-tests.md) tracks the native tests alongside their Playwright scenarios.

| Budget | Limit | Spike measured |
| :- | -: | :- |
| Download (dmg) | no limit | 139.4 MB; Windows setup.exe 122.8 MB, Linux deb 134.8 MB |
| Process start to first paint | 510 ms | 440 to 463 ms |
| CPU with every session idle, per 60 s | 2.4 s | 1.6 to 2.2 s |
| Frame interval while 8 sessions stream, p95 | 10.2 ms | 9.1 to 9.3 ms |
| Peak RSS while 8 sessions stream | 1,000 MB (860 MB until #503) | 777 to 780 MB; 903 to 908 MB with the thread view (#503) |
| Frame interval while a terminal prints 10 MB/s, p95 | 10.2 ms | 9.0 to 9.3 ms |
| Key to painted echo, p95 | 11.1 ms | 7.3 to 10.1 ms |
| RSS with 16 terminals of 6,000 lines | 1,150 MB | 852 to 1,048 MB |

The stream RSS limit moved with the thread view (#503), 2026-12-14, the idle Studio, every start at load 2.19 to 2.48, `ADE_FAKE_CHUNKS=2000`, 4 rounds A B then B A: the build before it, which drew each paragraph as plain text, peaks at 822 to 829 MB; the thread view at 903 to 908 MB, plus 10% gives 1,000 MB. Its stream CPU is 9.6 s against 4.4 to 4.6 s. Frame p95 was 18.3 ms for both builds in 7 of 8 runs: the display ran at 60 Hz after a reboot.

## Feature inventory: everything the five apps do

Sources: T3 Code `docs/user` and `docs/internals`, Capy `docs.capy.ai`, Zeron `README.md` and `ARCHITECTURE.md`, Paseo `docs/`, Orca `docs/site`. Read 2026-12-07. Every feature found there has a row. The last column is the milestone that builds it, or `No` with the reason in "Not planned".

A row that says "measure" may not ship before its cost is written in "Baseline".

### Sessions and sidebar

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Projects with threads under them | T3, Orca, Paseo | Sidebar tree: project > session | M2 |
| One status glyph per session, readable in one look: spinner working, amber needs you, green done and unread, red failed, gray idle | Orca, Capy, Paseo | One `Status` enum: starting, working, needs you, waiting, done, idle, failed, asleep. One glyph each, the same in sidebar, tab and palette | M2 |
| "Waiting" status that names the event it waits for ("Waiting on api#212 checks") | Capy | Last line of the thread and the row's subtitle | M10 |
| Sections Pinned, Working, Active, Settled, Snoozed; drag between them | T3 | Section is a field in the index record | M2 |
| Group by project, or one flat list sorted by attention | T3, Orca | A sort switch in the sidebar header | M2 |
| Archive, unarchive, delete; a message unarchives | Capy, Paseo | Archive is a flag in the index; delete unlinks the session log | M2 |
| Undo toast for 5 s after pin, settle, snooze, archive | T3 | One toast, one stored inverse action | M2 |
| Auto title from the first prompt; "Regenerate title" | T3, Paseo | Asks the session's own agent in a side turn: a second process of the same command, so the thread gets no extra turn and no second model setting is needed. Costs one model call per new session, and the agent keeps that call as a session of its own | M2 |
| Unread mark per session, cleared on visit; "mark unread" | Orca | A flag in the index | M2 |
| Scratch thread without a project, "Turn into project" | T3 | Folder under `~/.agents/app/scratch/` | M3 |
| Move a thread to another project | T3 | Rewrite the session's index record | M3 |
| Drop files onto a session row to attach them | T3 | Drop target on the row | M7 |
| Folders for threads | Capy | Covered by sections and projects | No |
| Session restore: worktrees, splits, scrollback, focused tab | Orca | Layout and focus in `index.log`; scrollback per terminal on disk | M7 |
| Session history of the provider (Claude, Codex) browsable and resumable | Orca, T3 | Import reads the provider's own session files into a session log | M12 |
| Hibernate an idle agent, resume the same session on return | Orca, Paseo | See "Mechanics" 7 | M2 |
| Resume interrupted sessions after a crash | Paseo, Zeron | See "Mechanics" 8 | M2 |
| Welcome page: verify one agent, import projects | T3 | First-run pane: find agent CLIs on `PATH`, pick a folder | M8 |

### Thread view

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Chat-first transcript, virtualized | T3, Zeron, Paseo | kit `message_scroller` and `virtual_list` | M1 |
| Markdown that streams block by block | Zeron, Paseo | See "Mechanics" 3 | M1 |
| Activity log: tool calls grouped into one expandable summary per run of calls | T3, Paseo | A group row over consecutive tool events | M1 |
| Tool call detail: input, status, exit code, live tail of output | T3 | Expands in place; long output keeps the last lines | M1 |
| Tool calls in chat: show all, hide successful, hide all, zen | T3 | One setting, applied when rows are built | M2 |
| "Open diff" on a file-change tool call | T3 | Jumps the diff pane to the file | M3 |
| Plan card and todo card | Paseo, T3 | ACP `plan` update as one card that updates in place | M1 |
| Expand or collapse keeps the clicked row at the same y | Paseo | See "Mechanics" 10 | M1 |
| Follow output, with a "scroll to bottom" pill when detached | Paseo | Anchor at the end unless the user scrolled | M1 |
| Turn footer: elapsed time, loader | Paseo | One row, see "Mechanics" 9 | M1 |
| Context window meter and token use per thread | Zeron, T3 | From ACP `usage_update`; a ring in the composer | M1 |
| Find in thread, `mod+f`, step through matches | T3 | Scan of the in-memory events | M2 |
| Rewind to an earlier message | Paseo | Retires rows, see "Mechanics" 5 | M9 |
| Select text in a message to fork or open a side chat with the quote | Capy | Selection menu | M9 |
| Agent questions with choices, custom answer and attachments | T3, Zeron | kit `questionnaire` | M1 |
| HTML renders and interactive MCP Apps inline | T3, Capy | A webview row | M14, measure |
| Inline images | Orca, T3 | GPUI image element; decoders are already in the graph | M1 |
| LaTeX math, Mermaid | Zeron, Orca | Shown as source text | No |
| Screen reader announcements of turn status; status in the window title | T3 | Accessibility announcements on status change | M7 |

### Composer

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Pickers: agent, model, effort, permission mode, workspace mode, branch, each with a shortcut | T3, Zeron, Orca | From ACP `set_mode` and `set_config_option`; `mod+shift+m/e/a/x`, `mod+shift+g` (workspace), `mod+shift+b` (start-from) | M1, M3 |
| `@` files, `@` threads, `@` pull requests | T3, Capy, Zeron | kit `searchable_list` popover; files by `git ls-files` | M1, M9 |
| `/` commands and skills from the agent | T3, Orca, Capy | ACP `available_commands_update` | M1 |
| Attach files and paste images | T3, Zeron | ACP image and resource content blocks | M1 |
| Draft kept per session | Zeron, Orca | In the index | M2 |
| While the agent works: steer (Enter), queue (Alt+Enter), interrupt (Cmd+Enter) | Capy, T3, Zeron | See "Mechanics" 15 | M2 |
| Queued follow-ups shown above the composer, editable until sent | Orca, Capy | A list on the session | M2 |
| Background start: submit and open the next empty draft | T3 | `mod+alt+enter` | M2 |
| Send and go to the next thread | T3 | `mod+enter` in an idle thread | M2 |
| Same prompt to several models: one session and worktree each | T3, Orca | Shift-click in the model picker | M3 |
| Enter sends or `mod+enter` sends | T3, Capy | One setting | M2 |
| Prompt links: a URL opens ADE with a prefilled draft | T3 | `agent://new?prompt=` URL scheme in the bundle | M8 |
| "Needs you" card above the composer | Capy | The open permission request or question, pinned there | M1 |
| Activity bar above the composer: everything still running, each with a stop button | Capy | Background commands, timers, watches, subagents | M10 |
| Dictation into the composer | T3, Zeron, Orca | kit `speech` feature: the system recognizer, no model in the binary; the mic button is built | M14, measured |
| Snap shot: capture a window with its accessibility text into the draft | T3, Zeron | `screencapture` plus the accessibility API | M14 |
| Plan first, wait for go-ahead | Capy | The agent's plan mode through `set_mode` | M1 |

### Permissions

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Permission mode per thread: ask, accept edits, auto, full access | T3, Orca | The agent's own modes; ADE only shows them | M1 |
| Approve once, always for this session, deny | all | ACP `request_permission` options as buttons | M1 |
| Default mode per agent for new sessions | Orca | A setting per agent | M12 |
| A subagent never exceeds its parent's mode | T3 | Enforced where a child session starts | M9 |
| Secrets requested in a private card, kept out of the transcript | T3 | The value goes to the process, the log stores a marker | M12 |
| Managed policy: an admin file locks settings and caps the mode | T3, Orca | Read-only `/Library/Application Support/Agent/policy.json` | M15 |

### Agents and accounts

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Native adapters for Codex and Claude Code | T3, Zeron, Orca | `codex`, `claude` | M5, M6 |
| One generic ACP adapter; any agent from the ACP Registry or any local command | T3, Paseo, Zeron | `acp` plus a list of known commands | M1, M12 |
| Any CLI in its own TUI | Orca | `terminal` adapter | M4 |
| Chat or CLI choice per agent; "Continue in chat" from a terminal session | Orca | Both views over one worktree | M7 |
| Detect installed agents; offer the install command in a terminal | Orca, T3, Zeron | Scan `PATH`; never installs silently | M12 |
| Command, arguments and environment per agent; login-shell environment | Orca, Paseo | Settings; environment read once from `$SHELL -lc env` | M12 |
| Several accounts per agent, one-click switch | Orca, Zeron | One config directory per account (`CODEX_HOME`, `CLAUDE_CONFIG_DIR`) | M12 |
| Rate limits, reset timers, credits per account | Orca, T3, Zeron | From the adapter where the protocol reports it (`account/*` in Codex) | M12 |
| Usage page: tokens, cache hits, cost per model over 24 h to 90 d | T3 | Fold over the session logs; kit `chart` | M12 |
| MCP servers added once, given to every agent | Orca, T3 | Passed in ACP `session/new` `mcpServers` | M12 |
| Skills list, hide a skill | T3, Capy, Orca | Reads the agent's skill directories | M12 |
| Hooks and memory files (`AGENTS.md`, `CLAUDE.md`) left to the agent | Orca | Nothing to build; shown in the file tree | M11 |
| Custom providers and models | Paseo | Belongs to the agent's own config | No |
| Text-generation model for titles, branch names, commit messages | T3 | The session's own agent, see "Auto title" | M3 |

### Projects and worktrees

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| A worktree per session | all | `git worktree add` under `~/.agents/app/worktrees/` | M3 |
| Workspace mode: new worktree, existing worktree, current checkout | Capy, T3 | Picker in the composer | M3 |
| Start-from picker: base ref, local branch, commit, remote branch | Orca | Picker; fetch first | M3 |
| Creation in the background with a progress row | Orca | See "Mechanics" 21 | M3 |
| Project file in the repo: setup, dev, test and cleanup scripts, default tabs, worktree defaults | T3 `t3.json`, Orca `orca.yaml` | `agent.json` at the repo root; ADE also reads `t3.json` scripts | M3 |
| Setup script on worktree creation; the agent waits for it | Orca, T3, Capy | `runOnWorktreeCreate` | M3 |
| Project actions as buttons that run in a terminal | T3 | Script rows in the session toolbar | M4 |
| Shared directories and copied ignored files (`.worktreeinclude`) | Orca | Symlink and copy after `worktree add` | M3 |
| Sparse checkout and submodule policy | T3, Orca | `worktree.sparse` and `worktree.submodules` passed to `git` | Later, built (#411) |
| Multi-repo project: aligned worktrees, one diff view, PR rollup | T3, Orca | A project holds a list of repos; one worktree each per session | Later |
| Branch switch blocked while a thread on that checkout runs | T3 | Guard in `workspace.rs` | M3 |
| Missing folder recovery: check again, choose folder | T3 | Banner at the end of the thread | M3 |
| Cleanup: remove worktree and branch, ask first when dirty | Orca | `git worktree remove` | M3 |
| Branch prefix setting; never push to `main`, `master`, `develop`, `release/*` | Capy | Guard before `git push` | M3 |
| Environment variables and secrets per project from Keychain or 1Password | Orca, T3 | Keychain through `security`; 1Password through `op` | M12 |
| Sleep a worktree: stop its processes, keep its state | Orca | Close every session and terminal of the worktree | M2 |
| Import from another app (Conductor worktrees) | Orca | "Open existing worktree" covers it | No |

### Review, git and pull requests

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Diff against the start-from ref, combined over all files | Orca, Zeron, T3 | kit `diff` over `git diff` | M3 |
| Collapsible unchanged regions, whitespace markers, find in diff | Orca, T3 | Options of the diff view | M3 |
| Image comparison | Orca | Two images side by side | M3 |
| Comment on one or several lines; all comments go to the agent as one line-anchored batch | Orca, T3 | Comments held on the session, sent as one prompt | M3 |
| Attribution: which lines the agent wrote, which a person wrote | Orca | Ranges recorded from `fs/write_text_file` and diff tool events; a gutter mark | M3 |
| Stage, commit, push, force-push with lease | Orca, T3 | `git` subprocess | M3 |
| Commit message and PR text written by the agent | Orca, T3 | A side turn | M3 |
| Git graph | Orca | `git log --graph` in a terminal | No |
| Conflict resolution | Orca, Capy | The agent resolves; ADE shows the conflicted files | M10 |
| Open a PR, draft or ready; "Open in ADE" link in the body | Capy, Orca, T3 | `gh pr create`; the link is a prompt link | M3 |
| PR page: checks, reviews, comments, merge menu (squash, merge, rebase, update branch, auto-merge) | Capy, Orca, T3 | `gh pr view --json`, `gh pr merge` | M10 |
| Stacked PRs with a "2/3" chip | Capy, Orca | Base branch per layer | M10 |
| PR owner: the thread that last pushed gets the PR's events | Capy | Session id in the index against the branch | M10 |
| Review agent: a second agent reviews the diff, the thread triages the findings | Capy | A child session with a review prompt | M9 |
| Issues: browse and link GitHub, Linear, Jira items to a worktree | Orca, T3 | GitHub through `gh issue`; Linear and Jira through the agent's MCP servers | M10 |
| Other forges: GitLab, Forgejo, Gitea, Bitbucket, Azure DevOps | T3, Paseo | `glab` where installed | No |
| Worktree checkpoint: an agent posts a short status onto its card | Orca | `agent status <text>` from inside the worktree | M13 |
| Edit files next to the diff | T3, Orca | kit editor | M11 |

### Terminal

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Terminal per worktree, many per session | all | `terminal.rs` | M4 |
| Scrollback kept across restarts: 5,000 lines and 8 MiB per terminal | T3, Zeron, Orca | Raw bytes on disk, replayed into `libghostty-vt` on open | M4 |
| Activity dot on a terminal tab, from agent hooks and the OSC title | Paseo, Orca | See "Mechanics" 11 | M4 |
| Detach is not close: the process outlives its pane | Zeron | The terminal belongs to the session, not to the pane | M4 |
| Search, selection, select all, page and jump keys | T3, Paseo | From `libghostty-vt` | M4 |
| OSC 52 clipboard, kitty keyboard protocol, clickable links and paths | Orca | From `libghostty-vt`; links open the diff, a file or the browser | M4 |
| Inline images (kitty graphics) | Orca | Costs the feature that M4 leaves off | No |
| Import a Ghostty theme | Orca | Parse `~/.config/ghostty/config` colors and font | M4 |
| Quick commands | Orca | The project scripts | M4 |
| Shell choice | T3 | `$SHELL`, a setting to override | M4 |
| Port forwarding and local preview discovery | Orca, Zeron | Detect a listening port of the worktree's processes, offer "open" | M14 |

### Layout and keyboard

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Tabs hold one thing each: chat, terminal, diff, file, PR, browser | Orca | kit `dock` panels | M7 |
| Drag a tab to a pane edge to split; move tabs between groups | Orca | kit `dock` | M7 |
| Right panel: diff, files, overview, subagent and side-chat tabs | T3, Capy | The third pane | M3, M9 |
| Overview tab: the thread's subagents, PRs, side threads | Capy | A list built from the index | M9 |
| Jump palette to any session, `mod+j`; command palette, `mod+k` | Orca, Capy, T3 | kit `command` | M7 |
| Quick open a file, `mod+p` | Orca | Same palette, file source | M11 |
| Next and previous tab, previous recent tab | Orca | Key bindings | M7 |
| Every command has an id; rebind in a file and in settings; unassign | T3, Orca, Paseo | `~/.agents/app/keybindings.json` | M7 |
| Full keyboard focus navigation | T3 | GPUI focus handles on every pane | M7 |
| Hover card with the full tab title | Orca | kit `tooltip` | M7 |
| Agent dashboard: kanban of Needs you, Working, Done, Idle | Orca | The sidebar sorted by status does this job | No |
| Pop-out window | Orca | A second GPUI window on a dock panel | M7 |
| Themes, light and dark, import VS Code and Ghostty themes | Zeron, T3, Orca | kit themes plus an importer | M15 |
| Custom CSS, Luau templates that replace the interface | T3, Zeron | Needs a script runtime | No |

### Notifications and activity

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| System notification when an agent finishes or needs you; click jumps to the pane | Orca, Paseo, T3, Capy | kit `notification`; the target is resolved at click time | M7 |
| Dock badge with the unread count | Orca | `NSApp.dockTile` | M7 |
| Sounds, per category, custom file | Orca | `NSSound`; no audio crate | M7 |
| Mute per workspace; categories on and off | Orca | Settings | M7 |
| Bell with unread notifications across sessions | Orca | A popover in the title bar | M7 |
| Activity inbox: newest-first feed of finished turns, blocked agents, new worktrees, with a preview of the last reply | Orca | A view over the index, no new data | M7 |
| Multi-select rows, one action for all | Orca | Selection in the sidebar list | M7 |
| Keep the computer awake while agents work | Capy, T3 | `caffeinate -i` child while any session works | M7 |
| Mobile push, Live Activities, widgets | T3, Orca, Paseo | Needs a push service | No |

### Many agents together

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Provider-native subagents: a card in the thread, a read-only timeline | T3, Orca, Zeron, Paseo | Child events under the parent session | M9 |
| Delegated subagent on another model, worktree or agent, with its own composer | T3 | A child session; the parent gets its final report | M9 |
| Side chat: a copy of the conversation in a right-pane tab, does not report back | Capy, Zeron | `session/load` of a copied log; `mod+shift+s` | M9 |
| Fork: full copy or summary, new worktree | Capy, T3 | Copy the log, or ask for a summary first | M9 |
| Portable handoff: switch agent mid-thread with a budgeted slice of history | T3 | See "Mechanics" 16 | M9 |
| Read another thread with `@`; message another thread | Capy | The agent's peer messaging (`agent/peers.rs`) | M9 |
| Coordinator ("Captain"): a long-lived session that starts crew sessions, reads their reports, and shows you only what needs you | Capy | A session with a coordinator prompt and the ADE tools below | M9 |
| Promote a thread to coordinator, demote it, move threads into a crew | Capy | A `parent` field in the index | M9 |
| Coordinator files: its rules, crew rules read every turn, notes, reports | Capy | A folder per coordinator: `AGENTS.md`, `CREW.md`, `NOTES.md`, `reports/` | M9 |
| Issues tab: each piece of work is an item assigned to one crew session | Capy | Task records, below | M9 |
| Orchestration model: run, task with dependencies, dispatch, message, decision gate | Orca | Task records in the coordinator's log; a gate is a "needs you" card | M9 |
| Nested workers to a depth limit; stopping a parent stops its children | Orca, T3 | For `agent` sessions the rules of ADR 0004: one generation, at most 8 managed sessions per orchestrator on one computer | M9 |
| Tools for agents: start a session, send a message, read a thread, set a status | Orca CLI, T3 "outside agents", Zeron MCP | Already in the agent: `StartSession`, `SendMessage`, `ListAgents`, `TaskStop` (ADR 0004). The window shows what they do | M9 |
| Bots with a persona and a schedule | Orca | A coordinator plus an automation | M10 |

### Automations and wake events

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| A thread sleeps and wakes on an event: CI result, review, merge, conflict, subagent, timer, background command | Capy | One `Wake` record per waiting session | M10 |
| Per event: react, keep as context, ignore | Capy | A setting per event kind | M10 |
| Watches with a stop button, with a time limit | Capy | Polls `gh` every 60 s while a watch is open; 30 days at most | M10 |
| Schedules: cron or RRULE, prechecks, session reuse | Orca, Capy, Paseo | Cron fields only; a timer in the running app | M10 |
| Loops and heartbeats | Paseo | A schedule that reuses its session | M10 |
| Workflows: durable scripts that chain agents, steps and approvals | T3 | The coordinator covers the use; no script runtime | No |
| Triggers from Slack, Linear, webhooks | Capy, Orca, T3, Paseo | Needs a public endpoint | No |
| Background service that runs without a window | T3, Paseo, Zeron | A session server is no child of the window and outlives it (ADR 0001). A schedule that must fire with the app closed is a `launchd` job that runs `agent -p` | M13 |

### Files and viewers

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| File tree with git status colors, live | Orca, Paseo | kit `tree`; see "Mechanics" 14 | M11 |
| Folder search and quick open | Orca, Zeron | `git ls-files` plus a fuzzy match | M11 |
| Code editor: autosave, conflict detection, format on save | Orca, T3 | kit editor (`ropey` is already in the graph) | M11, measure |
| Syntax highlighting | all | kit `syntect`, a reduced syntax set | M11, measure |
| Inline git blame | Orca | `git blame --porcelain` | M11 |
| Markdown preview with review annotations | Orca | kit markdown view; comments like diff comments | M11 |
| Image viewer | Orca | GPUI image | M11 |
| HTML preview | Orca, T3 | The webview | M14 |
| PDF, audio, video, CSV tables, notebooks | Orca | Opens in the system app | No |
| Drag and drop upload into the tree | Orca | Copy into the worktree | M11 |

### Browser and devices

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Preview browser beside the thread | T3, Orca, Zeron | `wry` (the kit has no `webview` feature at 0.13.0): the system WKWebView, no Chromium in the binary | M14, measure |
| Design mode: click an element, send its DOM, computed CSS, screenshot and a note to the agent | Orca, T3 | One injected script; the result becomes a prompt attachment | M14 |
| Agent drives the browser | Orca, T3 | The agent's own browser tool | No |
| Profiles, cookie import, extensions, password manager, default browser | Orca, T3 | A browser product, not an ADE | No |
| iOS simulator, Android emulator and device streaming | T3 | Needs platform toolchains in the app | No |
| Computer use | Orca | An agent tool, not a window feature | No |

### Remote and other devices

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Headless server; sessions outlive the window | Zeron, Paseo, T3, Orca | Already in the agent: every interactive session is an `agent serve` process (ADR 0001). The window attaches to it | M13 |
| CLI that scripts the app: sessions, worktrees, terminals, status | Orca, T3, Paseo, Zeron | Subcommands of the existing `agent` binary; `Agent.app` is only the window | M13 |
| SSH hosts: worktrees and agents on another machine | Orca | A session server on the other machine, reached over the tailnet (ADR 0002) | M13 |
| Remote access between your own machines | T3, Paseo, Orca | Tailscale only (ADR 0002) | M13 |
| Paired devices with permissions; additive allows | Paseo | See "Mechanics" 19 | M13 |
| Move a thread to another machine with branch, commits and uncommitted changes | Capy | `git bundle` plus a patch of the dirty state; refused during a merge or rebase | M13 |
| Phone or browser client | all | A small HTML page `agent serve` serves (ADR 0003) that reads the session's event stream (ADR 0006); no wasm client, see M13 | later |
| Native iOS and Android apps | Zeron, Paseo, Orca, T3 | Second and third codebase | No |
| Hosted relay, E2EE relay, Hub, T3 Connect | Paseo, T3, Zeron | Needs a hosted service | No |
| Multi-device sync by CRDT | Zeron | One host owns a session; clients attach to it | No |
| Cloud VMs per thread, machine billing | Capy, Orca | A cloud VM is an SSH host the user starts | No |
| Organization sharing, roles, guest links | Capy, T3 | Needs accounts and a server | No |

### Settings, extension and upkeep

| Feature | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Settings split: device preferences against project settings | T3 | `settings.json` against `agent.json` | M7 |
| Inheritance: project override, then settings, then repo file, then default | T3 | One lookup function | M3 |
| Auto update, release-candidate channel | all | A signed manifest and a swap of the `.app`; no updater framework | M8 |
| Plugins | Orca, Paseo, Zeron | The extension points are MCP servers, skills, the CLI and `agent.json`; no plugin runtime | No |
| Diagnostics page; let an agent triage an ADE problem from its logs | T3 | A log file and a "triage" prompt that points the agent at it | M15 |
| Localization | Zeron, Paseo, T3 | `rust-i18n` is in the kit's graph; English first | M15 |
| Telemetry | Orca, T3 | None | No |
| Performance regression checks: one bench per surface, A/B on one machine | T3, Paseo | See "Mechanics" 17 | M0, M2, M4 |

### Not planned, with the reason

- **Anything that needs a hosted service**: relay, Hub, cloud VMs, organization sharing, guest links, mobile push, webhook triggers. ADE is one binary on the user's machines. A cloud machine is reached as an SSH host.
- **Anything that needs a second runtime in the binary**: plugins, Luau templates, custom CSS, durable workflow scripts. Each would cost more than the whole ADE binary. Chromium was on this list until ADR 0008. The same needs are met by MCP servers, skills, the `agent` CLI, the coordinator and the system WKWebView.
- **Other products inside the product**: browser profiles and password manager, device streaming, notebooks, media viewers, a git graph. The system app or a terminal does it.
- **A second sync model**: CRDT documents. One host owns each session.

Embedded Chromium is the single thing that makes the other apps 200 MB. The gpui build uses the system WKWebView and opens everything else in the system browser; the Tauri build bundles Chromium on purpose (ADR 0008).

## UI inventory: every surface the five apps draw

Read from the component trees on 2026-12-07: T3 Code `apps/web/src/components`, Paseo `packages/app/src/{components,panels,screens}`, Orca `src/renderer/src/components`, Zeron `apps/zgx/ui/{ds,screens}`, and Capy's docs (closed source, so only what its docs show). "Feature inventory" lists what the apps do; this lists what they draw. A row that names a kit component uses it as is; a row without one is a GPUI element of ADE's own.

### Window chrome

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Title bar with drag region, window controls and a breadcrumb: project, worktree, branch | T3 `WorkspaceBreadcrumb`, Paseo `titlebar-drag-surface`, Zeron `title_bar` | kit `title_bar` | M2 |
| App rail: a vertical icon strip for the pages (sessions, activity, usage, settings), reorderable, can hide | Orca `app-rail` | Built in M7, then replaced by the sidebar footer icons (T3 chrome) | M7 |
| Status bar with segments: listening ports, SSH host, git blame of the cursor line, keep-awake, account gauges, an attention pill with a popover of what needs you | Orca `status-bar` | Built in M7, then replaced: keep-awake in the sidebar footer, the pill by the bell (T3 chrome); later segments need a new home | M7 |
| Update pill in the sidebar with release notes | T3 `SidebarUpdatePill`, Zeron `updates` | One row above the sidebar footer | M8 |
| Quit hold: hold `mod+q` while agents work, with a progress overlay | T3 `QuitHoldOverlay`, Paseo `quitting-overlay` | One overlay, shown only when a session works | M7 |
| Connection and host status dot | T3 `ConnectionStatusDot`, Paseo `host-status-dot` | Shown only for sessions on another machine | M13 |
| Startup splash | Paseo `startup-splash-screen` | The first frame is the window itself | No |
| Animated pet in the status bar | Orca `pet` | Draws frames for no information | No |

### Sidebar

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Project header: favicon from the repo or a monogram or an emoji, pin, collapse | T3 `ProjectFavicon` `ProjectMonogram`, Orca `workspace-emoji` | Favicon read from the repo once per run (#424: an index record would cost a format change for a few `stat` calls) | M2 |
| Session row: status glyph, title, subtitle (running command or what it waits for), relative time, diff stat (+12 -3), PR chip with checks, host badge, unread dot | T3 `SidebarThreadRow`, Orca worktree card, Paseo `agent-list` | One row element; each part appears when its milestone lands | M2 |
| Status ring around the project icon while any of its sessions works | Paseo `status-ring` | Mechanic 9 | M2 |
| Hover card on a row: last reply, branch, PR, checks | T3 `ThreadHoverCard`, Paseo `workspace-hover-card`, Orca `activity-thread-hover-card` | kit `popover` on hover | M7 |
| Unsent drafts as their own block | T3 `SidebarDraftBlock` | Sessions with a draft and no events | M2 |
| Section headers, drag between sections, drag to reorder | T3, Orca `SidebarSectionDragOverlay`, Paseo `drag-reorder` | kit `list` drag | M2 |
| Tree rail: child sessions indented under their parent with a rail to fold them | Paseo `tree-rail` `indent-rail` | kit `tree` | M9 |
| Card style switch: minimal row or PR card | Orca | One setting | M10 |
| Hidden projects section | Orca `HiddenProjectsSection` | A flag in the index | M2 |
| Saved views and filter chips (status, agent, project) | T3 `SavedViewsMenu`, Orca `PaletteFilterChips` | Filters over the index | M7 |
| Callout slot for setup notices (setup running, folder missing) | Paseo `sidebar-callout`, T3 `SidebarHostPressureWarning` | One callout at the sidebar top | M3 |
| Lanes: several sessions as parallel columns | Zeron `session_lanes` | kit `dock` with one column per session | M7 |
| Kanban dashboard of agents | Orca `dashboard` | The status sort does it | No |

### Thread: rows

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| User message: text, show more, attachment chips, context chips (file, terminal selection, PR), a review-comment card when the message came from diff comments | T3 `TimelineUserMessageRow` `UserMessageContextChips` `UserMessageReviewCommentCard`, Paseo `user-message` | M1; review card M3 | M1 |
| Assistant message: streaming markdown, code blocks with copy and language, tables, collapsible details, file links that open the file, thread links, external links | T3 `ChatMarkdown` `MarkdownCodeBlock` `MarkdownFileLink` `MarkdownThreadLink`, Zeron `markdown` | kit markdown view, mechanic 3 | M1 |
| Link chips: a link to a skill or a thread drawn as a chip | Zeron `link_chips` | Same element as composer chips | M2 |
| Reasoning block, folded | Paseo `thought` | One fold row | M1 |
| Work group: a run of tool calls as one summary row with an icon per kind | T3 `TimelineWorkGroupRows` `WorkLog` `TimelineToolActivityIcon` | Group row | M1 |
| Tool call detail: shell command with live output, file read, search results, file change with a diff preview | T3 `ShellCommandBlock` `FileReadResult` `FileSearchResults` `FileToolResult`, Paseo `tool-call-details`, Zeron `tool_detail` | Expands in place | M1 |
| Running tool label with a shimmer | Paseo `label-shimmer` | kit `shimmer`, held when not visible (mechanic 9) | M1 |
| Turn footer: elapsed time, tokens, cost, a compaction label | Paseo `turn-metrics` `message-compaction-label`, T3 `AgentElapsed` | One row per turn | M1 |
| System divider: mode change, model switch, compaction, handoff, resumed | T3 `TimelineSystemDivider` `V2LifecycleRow`, Orca `NativeChatDividerRow` | One divider row | M1 |
| Pending approval: the command or diff, Approve once, Always, Deny | T3 `TimelinePendingApprovalRow` | Inline row plus the "needs you" card | M1 |
| Question form: choices, custom answer, attachments | Paseo `question-form-card`, Zeron `asks` | kit `questionnaire` | M1 |
| Plan card with approve and edit | T3 `ProposedPlanCard`, Paseo `plan-card` | Updates in place | M1 |
| Task list | Paseo `task-list-row`, T3 `ThreadDetailsTasks` | From ACP `plan` entries | M1 |
| Images in messages, zoom, lightbox | T3 `ZoomableImage`, Paseo `attachment-lightbox`, Zeron `lightbox` | GPUI image, one lightbox overlay | M1 |
| Image annotation: draw on an image before sending it | T3 `ImageAnnotationOverlay`, Zeron `annotation` | Rectangles and arrows on a canvas element | M14 |
| Error banner and rate-limit banner with "switch account" or "switch model" | T3 `ThreadErrorBanner` `UsageLimitRecoveryBanner` `ProviderStatusBanner` | Banner row | M1; switch actions M12 |
| Worktree setup card: the setup script's live output | T3 `WorktreeSetupCard`, Paseo `setup-panel` | Terminal element in a row | M3 |
| Subagent card and a bar of running subagents above the composer | T3 `ProviderSubagentBar` `NativeChildWorkDialog`, Orca | Card opens the child in the right panel | M9 |
| Handoff card and banner | T3 `HandoffRequestCard` `ThreadHandoffBanner` | Row | M9 |
| Secret request card | T3 `SecretRequestCard` | Masked field | M12 |
| MCP sign-in card | T3 `McpSignInCard` | Opens the system browser | M12 |
| Link request: the agent asks to link a PR or issue | T3 `LinkRequestCard` | Row with Link and Dismiss | M10 |
| Trigger block: a turn started by a schedule or watch shows what started it | T3 `WorkflowOpeningBlock`, Orca `NativeChatAutomationCardDetails` | Row | M10 |
| HTML render and MCP App frame | T3 `HtmlRenderFrame` `McpAppFrame` | Webview row | M14 |
| Mermaid diagram, LaTeX math | T3 `MermaidDiagram`, Zeron `math` `mermaid` | Source text | No |
| Selection toolbar: select text in a reply to quote it, comment on it, fork or open a side chat | T3 `AssistantSelectionToolbar` `AssistantCitationChip`, Capy | Toolbar over the text selection | M9 |
| Message actions: copy, fork from here, rewind to here | T3 `MessageCopyButton`, Paseo `assistant-fork-menu` `rewind-menu` | Copy M1; fork and rewind M9 | M1 |

### Thread: around the rows

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Timeline minimap: a rail with one tick per turn, click or drag to jump | T3 `TimelineMinimap` | Painted from turn offsets the list already has | M2 |
| Visit watermark: a "new since your last visit" line | T3 `ThreadVisitWatermark` | Last seen `seq` in the index | M2 |
| Status line at the end: "Working 2m", "Waiting on api#212 checks" | T3 `ThreadStatusLine` `ThreadNow`, Capy | One row | M2; waiting M10 |
| Scroll-to-bottom pill | Paseo | Row overlay | M1 |
| Find bar with highlighted matches | T3 `ThreadFindBar` | Overlay | M2 |
| Read-only bar for an archived thread or one on another machine | T3 `ReadOnlyComposerBar`, Paseo `archived-agent-callout` | Replaces the composer | M2 |
| Header: title (rename in place), agent icon, branch, PR, panel toggles | T3 `ChatHeader` `PanelLayoutControls` | kit `toolbar` | M1 |
| Empty states: no project, no thread, the new-thread hero with the project name | T3 `NoProjectsHero` `DraftHeroHeadline`, Paseo `welcome-screen` | One element per state | M2 |
| Read aloud bar | T3 `ReadAloudBar` | `say`, the system voices with no new dependency | M14 |

### Composer

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Prompt editor with inline chips: file, model mention (`@opus`), skill, terminal selection | T3 `ComposerPromptEditorTiptap` `FileTagChip` `ModelMentionChip`, Zeron `composer_mentions` | kit input; inline chips are the first thing M1 verifies in it | M1 |
| Attachment strip with thumbnails, drop overlay for files | T3 `ComposerAttachmentStrip`, Zeron `drop_overlay`, Paseo `file-drop` | Row above the editor | M1 |
| `/` commands, `$` skills, `@` mentions, as a popover anchored to the caret | T3 `ComposerCommandMenu`, Zeron `invocations` `mention_launcher` | kit `searchable_list` | M1 |
| Controls bar: agent, model with a provider sidebar, effort slider, fast mode, permission mode, workspace mode, branch, host | T3 `ComposerControlsBar` `ProviderModelPicker` `ModelPickerSidebar` `EffortGlyph` `TraitsSpeed`, Zeron `model_picker` `effort_slider`, Paseo `combined-model-selector` | kit `select` and `popover`; one control per picker, folded into a menu when narrow | M1; workspace and branch M3; host M13 |
| Context window meter with a details popover | Paseo `context-window-meter`, Zeron `context_usage` | Ring | M1 |
| Usage limits next to the meter | T3 `ComposerUsageLimits` | Gauge | M12 |
| Banner stack above the composer: needs you, held send, setup running, agent update | T3 `ComposerBannerStack` | One stack, newest on top | M1 |
| Queue list: queued messages, edit, reorder, send now | T3 `QueuedRunsControl` | List above the editor | M2 |
| Stash: put a draft aside, restore it later | T3 `ComposerStashMenu` `ComposerStashBadge` | Drafts list per session | M2 |
| Send split button: send, queue, steer, interrupt | Zeron `split_button` | kit `button` group | M2 |
| Collapsed composer preview while reading far up | T3 `CollapsedComposerPromptPreview` | One-line bar | M2 |
| Prompt length warning | T3 `ComposerPromptLengthValidation` | Against the context window | M1 |
| Dictation pill with a level meter | T3 `VoiceInputPill`, Zeron `voice_wave`, Paseo `volume-meter` | kit `speech` | M14 |
| Realtime voice conversation overlay | Paseo `realtime-voice-overlay` | Needs a realtime model API | No |

### Right panel, panes and tabs

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Right panel tabs: diff, files, preview, PR, terminal, details, subagent, side chat, servers, automations | T3 `RightPanelTabs` `ThreadServersPanel` `ThreadAutomationsPanel`, Capy Overview | kit `tab_bar` in the third pane; each tab with its milestone | M3 |
| Details panel: PRs, issues, tasks, usage, machine load, relationships (parent, children, forks) | T3 `ThreadDetailsPanel` `ThreadRelationshipsControl` | Sections built from the index | M9 |
| Terminal drawer under the thread | T3 `ThreadTerminalDrawer` | Bottom dock panel | M4 |
| Floating terminal | Orca `floating-terminal` | A pop-out window with one terminal | M7 |
| Split with drop zones that preview where a dragged tab lands | Paseo `split-container` `split-drop-zone` | kit `dock` | M7 |
| New tab menu: agent, terminal, browser, file, quick commands | Orca `TabBarNewTabMenu`, Paseo `new-tab-panel` | Menu on `+` | M7 |
| Tab context menu: copy tab id, split, close others; confirm closing a pinned tab or a running terminal | Orca `CopyTabIdMenuItem` `RunningTerminalCloseDialog` | kit `menu` and `dialog` | M7 |
| Pane subtitle: working directory and branch | Paseo `pane-subtitle` | Second line in the tab header | M7 |
| Hidden tabs keep their state | Paseo `retained-panel` | gpui-fast retained mode does this | M7 |

### Diff and review

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Changed-files tree with status icons and +/- per file | T3 `DiffFileTree`, Paseo `diff-stat` `file-change-icon` | kit `tree` | M3 |
| Comment on a line or range: gutter click, draft card, saved card, send all | T3 `AnnotatableCodeView` `DiffCommentAnnotation`, Orca `diff-comments` | Row overlays in the kit `diff` | M3 |
| Unified and split views | T3, Orca | kit `diff` | M3 |
| Git actions: commit with a generated message, push, open PR, as one split button | T3 `GitActionsControl`, Zeron `git_changes` | Toolbar of the diff tab | M3 |
| Base ref picker, detached-HEAD badge | Orca `BaseRefPicker` `DetachedHeadBadge` | Diff toolbar | M3 |
| Open in: editor, Finder, terminal | T3 `OpenInPicker` | Menu | M3 |
| Attribution gutter | Orca | See "Review, git and pull requests" | M3 |
| Change breakdown: files by kind with +/- | T3 `ChangeBreakdownGrid` | Header of the PR summary | M10 |

### Pull requests and issues

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| PR list: groups, filters, rows with checks, review and merge cells | T3 `PullRequestsPage`, Orca `task-page` | kit `table` | M10 |
| PR detail with tabs: summary, timeline, code, guide | T3 `PullRequestDetailPanel` | Right-panel tab or a page | M10 |
| Comments with reactions, resolve thread, review form, reviewer and label pickers, title editor | T3 `pullRequest/*` | `gh api` calls | M10 |
| Stack header and layers, "2/3" chip | T3 `PullRequestStackHeader`, Capy | Chip and a popover | M10 |
| Checks popover | T3 `PullRequestChecksPopover` | From `gh pr checks` | M10 |
| Merge menu: squash, merge, rebase, update branch, auto-merge, with the reason it is blocked | Capy, T3 | kit `menu` | M10 |
| PR guide: an agent-written tour of the PR, stop by stop | T3 `guide/GuideTour` | A side turn returns the stops; a stepper over the diff | M10 |
| Issues list and detail with a comment composer | T3 `issue/*`, Orca | GitHub only | M10 |
| Jira and Linear boards | Orca `task-page-jira-board` | Through the agent's MCP servers, no board | No |

### Palettes and pickers

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Command palette: sessions, projects, actions, settings, themes, ports | T3 `CommandPalette*`, Zeron `command_palette` | kit `command` | M7 |
| Jump palette: live status per row, filter chips, a "new worktree" row | Orca `cmd-j` | Same palette, session source | M7 |
| Quick open and content search with highlighted lines | T3 `ProjectContentSearchDialog` | `git grep` in the background | M11 |
| Shortcut sheet | Paseo `keyboard-shortcuts-dialog` | Generated from the command ids | M7 |
| Shortcut recorder in settings | Zeron `shortcut_recorder` | One field element | M7 |
| New workspace dialog: name from the task, project, base ref, parent worktree, agent, run target | Orca `new-workspace` | The composer of a new session holds these pickers; no separate dialog | M3 |

### Overlays and feedback

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Toasts with an action or undo | all | kit `notification` | M2 |
| Confirm, rename and alert dialogs; sheets | all | kit `dialog` | M2 |
| Context menus on every row and tab | all | kit `menu` | M2 |
| Tooltips with the shortcut | all | kit `tooltip` and `kbd` | M2 |
| Error boundary with details and a report action | T3 `RenderErrorBoundary`, Paseo `root-error-boundary` | A panic aborts (release profile); a failed panel shows its error in place | M15 |
| Feature tips, product tours, star prompt | Orca `feature-tips` `contextual-tours` `star-nag` | Interrupts work | No |

### Pages

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Activity inbox: thread list and detail pane, unread, mark all read, multi-select | Orca `activity` | Page | M7 |
| Usage: charts per day and model, provider panes, recent sessions table | T3 `usage/*`, Orca `stats` | kit `chart` and `table` | M12 |
| Share card of usage | Orca `ShareUsageCard` | Needs hosting | No |
| Schedules | Paseo `schedules-screen`, T3 `ScheduledTasksSettings` | Page | M10 |
| Artifacts: reports and renders the agents left | Orca `artifacts`, Capy Drive | The coordinator's `reports/` as a list; no publish | M9 |
| Session history browser: provider sessions, search, resume in a new chat | Orca `AiVault*` | Page over the import of M12 | M12 |
| Projects page, add project, project settings | Paseo `projects-screen` `project-settings-screen` | Page | M3 |
| Settings: grouped panels, sidebar nav, search, a notice for device or project scope, an inheritance marker | T3 `settings/*`, Paseo `settings` | Pages generated from the settings schema | M7 |
| Agent settings: install, sign-in terminal, accounts, models | T3 `ProviderSettingsPanel`, Paseo `provider-installation` | Page | M12 |
| Account switcher with usage gauges and reset credits | Orca `status-bar` `CodexResetCredits` | Status bar menu | M12 |
| Welcome: agent setup, macOS permission checklist | T3 `WelcomePage` `PermissionChecklist`, Orca `macos-permissions` | First-run pane | M8 |
| Devices and hosts, pairing by QR code | T3 `qr-code`, Paseo `hosts` | Page | M13 |
| Diagnostics | T3 `DiagnosticsSettings` | Page | M15 |
| Theme picker and import | T3 `ThemeSettings`, Zeron `themes` | Page | M15 |
| Theme CSS editor | T3 `ThemeCssEditor` | No CSS | No |
| Workflows page | T3 `workflows/*` | No workflows | No |

### Terminal pane

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Header: title, activity dot, shell or agent icon | Orca `TerminalPane`, Paseo `terminal-profile-icon` | Tab header | M4 |
| Restart chip for an agent that exited, "Resume in chat" | Orca `CodexRestartChip` `TerminalPaneResumeInChatButton` | Chip over the pane | M7 |
| Warning banner on top of the pane | Orca `PaneTopWarningBanner` | Row | M4 |
| Context menu: copy, paste, copy the agent session id | Orca `TerminalContextMenu` | kit `menu` | M4 |
| Quick commands button | Orca `TabBarQuickCommandsButton` | The project scripts | M4 |
| Close confirmation while a process runs | Orca `RunningTerminalCloseDialog` | kit `dialog` | M4 |

### Files, preview and browser

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| File explorer: icons per file type, breadcrumbs, actions menu, drag and drop | T3 `FileExplorerPane`, Paseo `file-explorer-pane` `material-file-icons` | kit `tree`; one icon set, size measured first | M11 |
| Code editor with folds and find | Zeron `code_editor` `code_folds` | kit editor | M11 |
| Viewers: markdown, large text, image | T3 `files/*`, Zeron `file_viewer` | Three viewers | M11 |
| Viewers: PDF, office, EPUB, fonts, notebooks, audio, video, tables | T3 `files/*`, Orca | Opens in the system app | No |
| Preview panel: URL row, back, reload, zoom, find, local-server cards, recent URLs, an unreachable state | T3 `preview/*` | `wry` | M14 |
| Preview mini player that stays visible while the thread scrolls | T3 `ThreadPreviewMiniPlayer` | Webview in a floating panel | M14 |
| Agent cursor drawn on the preview | T3 `AgentBrowserCursor` | Agent does not drive the browser | No |
| Device streaming views | T3 `device/*` | See "Browser and devices" | No |

### Motion and look

| UI | Seen in | In ADE | Where |
| :- | :- | :- | :- |
| Loader, shimmer, status ring | Paseo `synced-loader` `label-shimmer` `status-ring`, Zeron `agent_loader` | One clock, mechanic 9 | M1 |
| Reduced motion | Paseo `indicator-motion`, T3 | System setting read at start and on change | M7 |
| Provider icons and an accent color per agent | Zeron `agent_mark`, T3 `ProviderAccentColorPicker` | SVG icons through the kit's `assets` | M1; accent M12 |
| Avatar for a coordinator | Capy "face" | Monogram with the accent color | M9 |
| Rolling numbers and fading text | Zeron `roll_text` `fade_text` | Frames for no information | No |
| Glass, blur and wallpaper | Zeron `glass` `wallpaper` | A blur costs GPU every frame | No |

## Mechanics taken

Technical approaches from the five codebases, each with the number it came with.

1. **Stream coalescer** (Paseo `agent-stream-performance.md`): leading and trailing throttle, at most one message per 60 ms per agent on its wire. ADE has no wire between agent and UI, so the window is one frame: the first chunk after idle commits at once, a burst commits once per frame.
2. **Paced reveal** (Paseo): streamed text is revealed at a steady rate, not in the bursts the provider sends. A reveal position per streaming message, advanced by the frame clock.
3. **Block-level markdown streaming** (Zeron `chat.rs`): appended text goes only to a draft block; finished blocks are never touched again. In retained mode a finished block is laid out once. The kit has `examples/stream-markdown`.
4. **Bounded items** (Paseo `timeline-sync.md`, Zeron): a tool call holds at most 64 KiB, any other item 256 KiB; longer strings are cut with a `…[truncated 12.3 MB]` marker, strings up to 1 KiB stay whole. A diff is capped at 3 MiB. Applied before an event is stored, so the store bench's record size is a hard limit.
5. **Owned, append-only history** (Paseo): rewind, import and reload never delete a row. Rewind appends a record that retires a range. This is the log store's native shape.
6. **Run journal with a sequence number** (Zeron): each event carries `seq`; a crash leaves an `aborted` stamp on the open turn at the next start. A client of `agent serve` resumes from its last `seq`.
7. **Runtime residency and hibernation** (Paseo, Orca): a session can be closed without being archived. It keeps identity, log, worktree, title and unread state and releases its process. Hibernate when all hold: status done, not visible, no key since done, idle for 30 minutes (1 minute to 24 hours), no child session still working. The next prompt resumes by the agent's session id.
8. **Resume on startup** (Paseo): off by default. Only sessions recorded as working qualify; ADE reopens them and sends `Resume working.`. No retry loop.
9. **Running indicators that cost nothing** (Paseo `running-indicators.md`): an indicator is moving, held (not visible: runs nothing, keeps its place) or resting (reduced motion: one still frame). In ADE one clock entity drives every visible indicator, and it stops when none is visible, so a working session in a hidden pane draws no frames. Checked by the idle CPU budget with 8 working sessions and the window hidden.
10. **Disclosure hold** (Paseo `agent-stream-disclosure.md`): expanding or collapsing a row keeps the clicked trigger at the same y in the first painted frame, with no animation; following the output resumes only if the list is at its end.
11. **Activity from hooks** (Paseo `terminal-activity.md`, Orca): each terminal gets `AGENT_TERMINAL_ID`, `AGENT_ACTIVITY_TOKEN` and `AGENT_SOCKET`. Agent hooks run `agent hook <agent> <event>`, which maps the event to working or idle and writes it to the socket. The tracker fires only on a change and passes the previous state, so working to idle sets the "done, unread" mark. The socket path is read from a file on every hook call, so a long-lived agent finds ADE again after a restart. The OSC title is the fallback for agents without hooks.
12. **Terminal output throttle** (Paseo `terminal-performance.md`): leading and trailing, 5 ms. The first chunk after idle flushes at once, so a key echo is never delayed by the window.
13. **Detach is not close** (Zeron): a terminal keeps a replay buffer (1 MB there, 8 MiB here) and its process when no pane shows it.
14. **File observation** (Paseo `file-observation.md`): one recursive native watcher per root, ignore rules from `git`, and a canary write that proves the watcher delivers; without it, poll. `notify` is already in the kit's graph.
15. **Steering mailbox** (Zeron, Capy): a message to a working agent is delivered at the next step boundary (steer), at the end of the turn (queue), or now (interrupt). Where the adapter cannot steer, steer falls back to queue and the composer says so.
16. **Portable handoff budget** (T3 `portable-handoffs.md`): a new provider session gets a slice of history of at most 16,000 tokens (range 1,024 to 64,000); without a tokenizer, 1 token per UTF-8 byte.
17. **A/B benches** (T3 `16_performance-regressions.md`): compare two builds on one machine in alternating order (A B, then B A) with an A/A noise floor; a single run on a loaded machine says nothing. `scripts/bench.sh <refA> <refB>` does this for the start, frame and stream benches; M4 adds the terminal bench.
18. **Additive formats** (Zeron): every stored or wire field is optional with a serde default; a feature between two ADE versions is gated by a capability list in the handshake.
19. **Additive permissions** (Paseo `permissions.md`): a paired device holds a set of allows (`read`, `write`, `manage`); a missing allow denies; there is no deny rule and no role. Not taken: ADR 0002 keeps one trust level per tailnet (ADR 0006).
20. **Mark before execute** (Zeron): an automation run is recorded before it starts, so a crash does not run it twice.
21. **Background creation** (Orca): `git fetch` and `git worktree add` run off the UI thread; the session row appears at once with a progress line, and the first prompt is held until setup ends.
22. **Warm start** (Zeron `screens/chat/warm.luau`): a new session's agent process starts when its composer gets focus, while the first message is still being typed, so Enter gets an answer without the agent's own start time. A session that is never sent closes its process when the draft is dropped. Until the first prompt the model menu offers the other agents: a pick stops the warm agent and warms the picked one in the same session.
## Agent adapters

One internal event model, four ways in. The model is the set of ACP `session/update` variants, because ACP already names everything the UI draws: message chunk, tool call and its status, diff, plan, permission request, usage. The ACP adapter passes events through; the others translate into the same events.

| Adapter | Talks to | Protocol | Verified here |
| :- | :- | :- | :- |
| `acp` | `agent acp` (default), Gemini CLI, OpenCode, Copilot, Cursor | ACP: JSON-RPC 2.0 over stdio | `agent acp` yes (`cli/src/acp.rs`); the others are not installed on this machine |
| `codex` | `codex app-server` | Codex's own JSON-RPC over stdio: `thread/*`, `turn/*`, `item/*` notifications, approval requests | yes, codex-cli 0.175.0; `codex app-server generate-json-schema` prints the schema |
| `claude` | `claude` in stream-json mode, the interface the Claude Agent SDK wraps | JSONL over stdio | yes on the Studio, Claude Code 2.1.339; M6 runs it through the `claude-agent-acp` bridge and the `acp` adapter, so no `claude` adapter is written (see "M6 state") |
| `terminal` | any CLI at all | none: the agent's own TUI in a terminal pane | needs M4 |

The `terminal` adapter is why the list of supported agents is open-ended on day one: an agent with no adapter still runs, in its own TUI, in its own worktree, with the diff pane next to it. A session can show both: chat from a structured adapter and a terminal in the same worktree.

Shape in code: `enum Agent { Acp(..), Codex(..), Claude(..), Terminal(..) }` with four functions that match on it: start, send prompt, cancel, answer a permission request. Each adapter is one file that turns its process's output lines into `Event` values. No trait objects, no registry: a new adapter is one file and one enum arm.

Each adapter is tested the same way: a transcript recorded from the real CLI goes in, the expected list of `Event` values comes out. The test fails when the mapping changes.

## Store

The agents do not share a way to list or replay sessions, and a terminal session has none, so ADE keeps its own copy of every session. That copy also makes ADE faster: a past thread opens from disk without starting an agent process; the agent starts on the first new prompt and resumes by its own session id.

Decision: an append-only log, written by ADE itself, no database library.

Why, from the measurement above:

- Binary: 0.02 MB against 1.07 MB for SQLite and 0.44 MB for redb.
- Disk: 49.2 MB against 58.1 MB (SQLite) and 136.0 MB (redb) for the same events.
- Reopen: 0.02 ms against 0.43 ms (SQLite) and 2.86 ms (redb).
- Write: the three overlap (375 to 611 ms per 100,000 events), so no claim either way.
- Read: the log is the slowest, 1.42 to 4.41 ms for 2,000 events against 0.45 ms for SQLite. It still fits in one frame and runs off the UI thread.

ADE never runs an ad-hoc query. It needs four operations: append an event, read one session in order, list sessions, save small settings. An ordered file does the first two; a small map in memory does the others.

```
~/.agents/app/
  index.log            projects, session metadata, window layout
  sessions/<id>.log    the events of one session, append only
```

- Record: `[u32 length][u32 crc32][JSON payload]`. `crc32fast` and `serde_json` are already in the kit's graph, so the store adds no crate.
- `index.log` holds last-write-wins records keyed by id. It is replayed into a map at start and rewritten (temp file, then rename) when it grows past 1 MiB and four times its live size.
- Appends are coalesced once per frame, the same tick that notifies the UI. `sync_data` runs at the end of a turn and on quit.
- A crash can tear the last record. On open, reading stops at the first record whose length or checksum fails and the file is truncated there.
- Delete a session: unlink its file. Archive: a flag in the index.

`shortcut: search across sessions scans every log (73 ms for 100,000 events, see "Baseline") and one writer process only; move to SQLite (+1.07 MB) when the scan passes a frame budget the user feels or a second writer is needed.` The `Event` JSON is the stable format, so that move is an import, not a redesign.

## Terminal

`libghostty-vt` (Ghostty's terminal core, through `Uzaaft/libghostty-rs`) holds the terminal state: parser, screen, scrollback, selection, search, key and mouse encoding. It does not draw. ADE adds two things:

- A PTY: `portable-pty` (0.08 MB).
- One GPUI element that paints the cell grid from `RenderState`. It uses the library's dirty tracking, so a frame repaints only the rows that changed, and it notifies only its own entity. The reader thread feeds bytes to `vt_write` and coalesces to one notify per frame.

Build choices, from the measurement:

- Zig `ReleaseSmall`: 0.70 MB and 245 to 283 MB/s. `ReleaseFast` costs 0.36 MB more for 362 to 448 MB/s. A PTY does not come near either number, so `ReleaseSmall` ships. The crate picks it from `opt-level = "s"` by itself.
- `default-features = false`: no kitty graphics.
- Pin by git revision. The crates.io release 0.2.2 pins a Ghostty commit that demands Zig 0.15.2 and fails with Zig 0.17.1 (measured). Revision `2ebb50d` builds with Zig 0.17.1, which the MacBook and the Studio both have.
- The build script downloads the Ghostty source. CI sets `GHOSTTY_SOURCE_DIR` to a fetched checkout so the build needs no network.

The same element serves three uses: the `terminal` adapter, a shell in a session's worktree, and the output of ACP `terminal/*` commands.

## The complexity this plan still removes

1. **One event model.** Four adapters, one `Event` enum, one thread view, one store format.
2. **No database library.** See "Store".
3. **No git library.** Worktrees and diffs shell out to `git` (`git worktree add`, `git diff`).
4. **No async runtime of its own.** The GPUI executor is already in the binary. A background task reads each process's output. No tokio.
5. **No editor of its own.** The diff view is read-only (the kit's `diff` component, which parses a patch) and "Open in editor" runs the user's editor. M11 turns on the kit's editor component after it measures the cost.
6. **No terminal renderer stack.** No second GPU pipeline, no font stack of its own: the grid is painted with GPUI's text system.
7. **No server.** Every feature of the five apps that needs a hosted service is cut or is rebuilt on what the user already has: `git`, `gh`, `ssh`, Tailscale, Keychain, `launchd`.
8. **No second command.** The app adds no binary to `PATH`. `serve`, `hook`, `status` and every scripting command are subcommands of the existing `agent` binary; `Agent.app` is only the window. The session server (ADR 0001) and the session tools (ADR 0004) already exist there.
9. **No second multi-agent protocol.** Subagents, crews, side chats and forks are all one thing: a session with a `parent` field.

## Architecture

Up to v0.1.138: one crate, one binary, `ade`. It lived in `ade/` in this repo with its own `Cargo.toml` and `Cargo.lock`, not in a workspace with `cli/`, so the agent's lockfile, build and CI stay as they are. Living next to the agent lets one commit change both sides of ACP and lets CI run the `acp` adapter against the real `agent acp`.

```
ade/
  Cargo.toml          gpui-kit, serde, serde_json, crc32fast, libghostty-vt, portable-pty
  rust-toolchain.toml 1.100.0
  .gitignore          /target and /dist, nothing inherited
  scripts/size.sh     builds, measures, fails above the budgets
  src/
    main.rs           boot, window, key bindings, --bench-start
    event.rs          the Event enum, shared by adapters, store and UI
    agents/
      mod.rs          enum Agent and its four functions
      rpc.rs          JSON-RPC 2.0 over a child's stdio, used by acp and codex
      acp.rs
      codex.rs
    session.rs        Session entity: events, status, the agent or terminal it owns
    store.rs          the append-only log and the index
    terminal.rs       PTY, libghostty-vt state, reader thread
    workspace.rs      projects, worktrees, merge, discard, push (git subprocess)
    review.rs         a worktree's diff, the agent's lines, comments as one prompt
    ui/
      sidebar.rs      projects > sessions, a status dot per session
      projects.rs     the Projects page: add a folder, edit its settings override
      files.rs        the Files tab: the folder's files as a tree
      thread.rs       event list (message_scroller, virtual_list)
      composer.rs     prompt input, @ files, agent, model and mode pickers
      diff.rs         changed files and the patch, inline comments
      workspace.rs    workspace and start-from pickers, script approval dialog
      term.rs         the grid element
      palette.rs      jump to any session or project
```

Added by later milestones, one file each in `ade/src/`: `wake.rs` (M10, wake records, watches, schedules), `forge.rs` (M10, `gh` subprocess), `agents/attach.rs` (M13, the client of a session server, an adapter beside `acp`), `ui/editor.rs` (M11), `ui/usage.rs` (M12), `ui/browser.rs` (M14). Added to the agent in `cli/`: the `hook` subcommand (M4), the `status` subcommand (M9), the event stream on the session server (M13). Child sessions, crews, side chats and forks add no file: they are `session.rs` with a `parent`.

The `acp` adapter in one paragraph: spawn the agent command, send `initialize`, then `session/new`, `session/load` or `session/resume`. Requests carry an id and resolve a oneshot; `session/update` notifications become events. ADE answers the agent's own requests: `session/request_permission` with a dialog, `fs/read_text_file` and `fs/write_text_file` on the worktree, `terminal/create|output|wait_for_exit|kill|release` with a PTY. One agent process per session, the same shape as `cli/src/acp/router.rs`. The method list to cover is the one in `cli/src/acp.rs`, including `session/cancel`, `session/close`, `session/set_mode` and `session/set_config_option`.

Retained mode sets two rules for all UI code (`gpui-fast/docs/retained-mode.md`):

- `cx.notify()` only on the entity whose data changed. A session streaming in the background repaints its sidebar row, not the window.
- Input is coalesced: a reader appends to its session or terminal and notifies once per frame, not once per chunk.

These two rules keep idle CPU at zero and hold the frame budget with 8 streams. `GPUI_VIEW_RETENTION=0` turns retention off to compare.

## Build profiles

```toml
[profile.release]            # what ships
opt-level = "s"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true

[profile.dev]
debug = "line-tables-only"

[profile.dev.package]        # the list gpui-kit itself raises in dev
gpui-fast = { opt-level = 3 }
gpui-fast-platform = { opt-level = 3 }
taffy = { opt-level = 3 }
rustybuzz = { opt-level = 3 }
ttf-parser = { opt-level = 3 }
resvg = { opt-level = 3 }
```

`opt-level = 3` doubles the window binary (9.30 to 18.00 MB). This is the one place where the speed and size goals conflict, so M0 measures three release variants on the same frame bench: all `s`, all `3` with fat LTO, and `s` with `opt-level = 3` only for the six render packages above. The smallest one that holds the frame budget ships. Measured in M0: all `s` ships, see "M0, measured". M2 reruns the comparison on its replay bench.

Kit features stay off until a milestone turns one on with its cost written here: `syntect`, `tree-sitter`, `speech`, `x11`, `web-threads` (needs nightly), `inspector`. The `assets` feature costs 0.05 MB and stays on.

Build needs (the Tauri app adds Bun, CMake and Ninja, see `CONTRIBUTING.md`): Rust 1.100.0 and Zig 0.17.x. Every build and test run goes to the Studio: `offload 'cargo gc build --release'`.

## Milestones

Each ends with a check that can fail.

**M0. Skeleton and gates.** The crate, the profiles, `scripts/size.sh`, `--bench-start`, a window with the empty three-pane layout (kit `dock` or `resizable`).
Check: `scripts/size.sh` passes at 10 MB and fails when the limit is set to 9 MB. `ade --bench-start` prints a number; it goes into "Baseline". The three profile variants are measured and one is picked.

**M1. One session over ACP, stored.** `event.rs`, `rpc.rs`, the `acp` adapter, `store.rs`. Spawn `agent acp`, send a prompt, stream the reply into the thread view, cancel, answer a permission request. Quit and reopen: the thread is there before any agent process starts. The thread view has every M1 row of "Thread view", "Composer" and "Permissions": block-level markdown, grouped tool calls, plan card, questions, the "needs you" card, the context meter, the pickers, `@` files, `/` commands, attachments. Mechanics 1 to 6, 9 and 10.
Check: the adapter test (recorded ACP transcript in, expected events out) fails when the transcript is reordered. The store test writes events, cuts the file in the middle of the last record, reopens and asserts every whole record is back and the torn one is gone. A test feeds one tool call of 1 MB and asserts the stored record is at most 64 KiB and carries the truncation marker. A test expands a row in a list of 2,000 and asserts the trigger's y did not change. One manual run against the real `agent acp`.

**M2. Many sessions.** Sidebar with projects and sessions, the `Status` enum with one glyph each, sessions run in parallel, the index in `index.log`. Sections, pin, snooze, archive, the undo toast, unread marks, auto titles, drafts, steer, queue and interrupt, background start, find in thread, the tool-call visibility setting, hibernation and resume on startup (mechanics 7, 8, 15).
Check: a bench starts 8 fake agents streaming at 200 chunks per second and reports p95 frame time and RSS against the budgets. After they finish, the idle CPU check passes. The same bench with `GPUI_VIEW_RETENTION=0` must be measurably worse, or the notify rules are not doing their job. With 8 sessions working and the window hidden, the idle CPU check passes (mechanic 9). A test hibernates a done session, asserts its process is gone, sends a prompt and asserts the same agent session id resumes.

M2 state on 2026-12-08. Built: the sidebar (by project or by attention in sections, status glyphs, context menu with pin, settle, snooze, archive, mark unread, delete), the undo toast, sessions that keep running when another is shown, drafts per session, the queue (Enter while working queues, since ACP cannot steer; `mod+enter` interrupts, or sends and shows the next session when idle; `mod+alt+enter` sends and opens a new session; Stop holds the queue), find in thread (`mod+f`), the tool-call visibility menu, hibernation after `hibernate_minutes` (default 30) and resume on start (`resume_on_start` in `settings.json`, off), the project in the title bar, the stream bench and the fake agent. Rounded cards: GPUI clips children to a rectangle, so each card paints a band of the window color outside its radius and its border over its content, and the resize handles draw no hairline at rest.
Then built: drag to reorder within a project or section and into another section (`SessionMeta::order`), auto titles (after the first turn, a side turn as "Auto title" defines it) and "Regenerate title", the Enter-or-`mod+enter` setting, project favicons or a monogram with a still ring while a session works, pinned and hidden projects, the drafts block, "Sleep project", a row subtitle with the tool running or the request waiting, the timeline minimap, the visit watermark (`SessionMeta::seen`), "Working 12 s" in the running turn's footer, find highlighting every matching row, the read-only bar for archived threads, the new-session hero and the empty sidebar, the stash, the split send menu (queue, interrupt, send and go next, send in the background, stash), moving queued prompts earlier, the collapsed composer while reading far up, chips for `$` skills and session links in prompts, Copy and "Edit as a new prompt" on thread rows, the settings menu, and tooltips with shortcuts (`cmd-b`, `cmd-alt-b`, `cmd-n`). "No key since done" in mechanic 7 holds by construction: the hibernation clock starts when a session is hidden, and keys only reach the shown one.
Simpler than the inventory says: find highlights rows, not the matched words; chips are drawn in prompts only, not in the agent's markdown; the minimap places ticks by row index; favicons are looked up once per run, not stored in the index.

**M3. Worktrees and review.** New session creates a worktree and a branch in the background (mechanic 21); workspace mode and start-from pickers; `agent.json` with setup scripts, shared directories and `.worktreeinclude`; scratch threads; the same prompt to several models. The diff pane shows `git diff` against the start-from ref with collapsible regions, image comparison and attribution marks; comments on diff lines go to the session as one batch; stage, commit, push and `gh pr create` with the text written by the agent; "merge" and "discard" remove the worktree.
Check: a test on a temp repo: create session, write a file through `fs/write_text_file`, assert the diff pane model lists it, discard, assert the worktree and branch are gone. Discard asks first when the worktree has uncommitted changes. A test with an `agent.json` setup script asserts the first prompt is sent only after the script exits. A test asserts `git push` to `main` is refused. A test writes two files, one through `fs/write_text_file` and one directly, and asserts only the first carries the agent mark.

M3 state on 2026-12-08. Built: a new session gets its own worktree and an `ade/<id>` branch (prefix from `branchPrefix`) under `~/.agents/app/worktrees/<repo>/`, made off the UI thread while the session holds its agent and first prompt (mechanic 21); each step shows in the thread and as the row's subtitle, and a callout at the sidebar top names sessions still being set up or whose folder is gone. The workspace picker (new worktree, current checkout, an existing worktree) and the start-from picker sit above the composer. `agent.json` gives the setup and cleanup scripts (or a `t3.json` setup), shared links and `startFrom`; `.worktreeinclude` copies ignored files. A script runs only after the user approves its exact text, once per repo. `SessionMeta::project` keeps a worktree session under its repo in the sidebar. The diff pane shows the changes against the start-from commit with untracked files and folded context, before and after for images, a mark on each line the agent wrote through `fs/write_text_file`, and line comments that live on the session and go to the agent as one prompt. Commit all, Push (never to `main`, `master`, `develop` or `release/*`), Force push with lease after a rejection, and Create PR, which runs `gh pr create` after a push with the title and body from a side turn. "Write" fills the commit message from a side turn too. Merge and Discard remove the worktree and branch: Discard first names what would be lost, both stop while another session's turn runs in the worktree or in the checkout a merge writes to, and the session is archived. A missing folder gets a banner at the end of the thread with Check again and Choose folder. The store skips records it cannot read and keeps them.
Then built: after the first turn a side turn names the branch from the task, `<prefix><2 to 5 words>`, once and only before a push. `git branch -m` moves the worktree's HEAD and the branch's `adeBase` and `adeStartFrom`, and the folder keeps its session-id name, so the agent's cwd stays. A box per changed file in the diff pane stages or unstages it; Commit takes the staged set, Commit all everything. Scratch sessions (the sidebar's file button) each get a folder under `~/.agents/app/scratch/` and are listed together; "Turn into project" runs `git init` there and lists the folder as its own project. Shift-click on a model in the model picker sends the draft to a new session of the project with that model, in its own worktree when the workspace picker says so; the draft stays, so each shift-click adds a model.
Then built: the title bar rereads the branch on every notice, so a rename, a new worktree or a moved folder shows at once. "Move to <project>" in a row's menu rewrites the index record (`cwd` and `project`) and restarts an open session's agent there. "Open diff" on a file change in the thread opens the right panel and scrolls the diff to the file, or keeps the jump until a refresh lists it.
Then built: every setting goes through one lookup, per key: the project's override, then `settings.json`, then the repo's `agent.json`, then the default; a choice made in ADE writes only the keys that differ from what is in effect, so it holds over `agent.json`. A project added without a session is a project record in `index.log` and gets a sidebar group; the Projects page adds a folder and edits its branch prefix, start-from, setup and cleanup scripts and hibernate minutes as that project's override. The diff pane has a base picker (start commit, or where HEAD parts with a branch or tag), a Detached HEAD badge, find with match count and previous/next, a whitespace toggle marking tabs and trailing runs (kit span highlights), and a changed-files tree with status letter, +/- per file and the stage box. Create PR is a menu: ready for review or draft; each body ends with an "Open in ADE" `agent://new?prompt=` link, which opens ADE once M8 registers the scheme. "Open in" lists the installed editors, Finder and the installed terminals. The right panel has Diff and Files tabs (kit `tab_bar`); Files lists the folder's files as a tree and a click opens one. The setup script's stdout and stderr stream line by line into a card at the end of the thread while it runs. Worktree creations hold one lock around their git writes, since two at once failed on git's config lock. Sparse checkout and submodule policy moved to "Later".
Then fixed: a session still in the main checkout (the one opened at start, the one shown after Merge or Discard) moves on its first prompt into a new worktree when the workspace picker says "New worktree", made as for a new session with the setup approval and gate, and its agent restarts there before the prompt goes; with "Current checkout" it stays. A first prompt sent before the pickers have read the repository is held until they have, then the same rule applies; a held prompt never goes to an agent already running. An agent that finishes starting after its session moved is closed and started again in the new folder. The projects page shows each unset field's inherited value and its source as the placeholder ("ade/, from default", "repo/, from agent.json", "me/, from settings.json"). A diff refresh that finds HEAD on another branch or detached rereads the title bar's branch. In a narrow right panel the diff summary truncates to a minimum width with a tooltip, the action row wraps, and the find counter keeps a fixed width.
Then fixed after review round 2: a failed setup script no longer refuses the agent; the worktree stays, the error and the script's last lines go to the thread as an error, and the agent starts (only a failed worktree add, share or copy refuses). A setup script that leaves a background process running ends when the script does. A setting changed in ADE goes into the project's override when that override already sets the key, else into `settings.json`; on open, top-level keys of an M2 `settings.json` equal to their default are dropped so `agent.json` can set them; `settings.json` is written through a temporary file and a rename, and one that cannot be read stops the start instead of being replaced; a project override that does not resolve is reported once and left out. These three choices are reversible. Delete on a session in a worktree ADE made goes through Discard first and then deletes the session; "Move to <project>" is offered only for sessions in their project's own folder. Discard also names the ignored files `worktree remove --force` deletes. Switching agents starts the new session in the project, not in the old session's worktree. A prompt sent from diff comments shows in the thread as a card of its comments, each under its file and line. `mod+shift+g` opens the workspace picker and `mod+shift+b` the start-from picker. A click in the Files tab shows an executable, `.command`, `.app` or another file kind that runs when opened in Finder instead of opening it. Side turns (branch name, commit message, PR text) stop after 120 s and turn down any permission request or question. A new scratch session gets its own folder. "Current checkout" puts the session in the project folder, which may sit below the repo root. Push also refuses the branch `origin/HEAD` names; `adeBase` from git config must name a commit; the cleanup question names where the script came from; a branch is not renamed while another session's turn runs in its worktree; approvals made at once are all kept. The diff lists at most 300 untracked files and counts the rest, and leaves out an untracked file larger than the room left; refreshes asked for during a read run once after it. The Files tab lists only while it shows, off the UI thread. The window keeps the settings in effect instead of reading `agent.json` on each render, and runs `gh pr view` (15 s limit) only when a notice changed the branch.
Simpler than the inventory says: agent marks come only from `fs/write_text_file`, not from terminal or tool edits; the git actions are separate buttons, not one split button; dev and test scripts and the default tabs come with M4's terminal; start from a commit id is not offered, only branches and tags; the setup card is plain text until M4. Downgrading to an M2 build loses the project records.
Shortcuts, each marked `shortcut:` in the code: a new session in another project than the shown one starts in that project's folder; its first prompt moves it into a worktree as that project's pickers say, once the session is shown (pickers are read per shown project); a comment whose text holds a new line followed by "- " shows as two in the review card; the sidebar callout checks only sessions opened in this run; a person's edit after the agent's write can shift the agent marks below it; push goes to `origin`; Windows lets a hung git or script run on past its limit. The guard on busy sessions reads `working` from the index.

**M4. Terminal.** `terminal.rs`, `ui/term.rs`, the `terminal` adapter, a shell per worktree, ACP `terminal/*` on a real PTY. Scrollback of 5,000 lines and 8 MiB kept on disk, detach without close, the activity dot from `agent hook` and the OSC title, the 5 ms throttle, search, links, Ghostty theme import, project scripts as buttons (mechanics 11 to 13).
Check: a test feeds a recorded byte stream to the terminal state and compares the cell grid to a stored snapshot. The bench prints 10 MB/s into a visible terminal and reports p95 frame time. A bench measures key to painted echo while the terminal is idle and reports p95 against one frame. A test runs `agent hook claude Stop` against a socket and asserts one working-to-idle transition. `vim` and one agent TUI run by hand: keys, mouse, resize, selection, copy. The size gate still passes.

M4 state on 2026-12-08. Built: a terminal drawer per worktree on `libghostty-vt` and a PTY (`portable-pty`), reused for the same worktree and name and replaced only after its program exits; it follows the shown session into and out of its worktree. ACP `terminal/*` runs on that PTY, and the `terminal` adapter runs an agent's own TUI (Claude Code and Codex in a terminal are in the agent list). Scrollback of 5,000 lines and 8 MiB on disk, detach without close, the activity dot from `agent hook` (`cli/src/hook.rs`) and the OSC title, search, links, Ghostty theme import, and the project's scripts from `agent.json` or `t3.json` as buttons. Text from input methods and dead keys reaches the program as UTF-8. Benches and size: see "M4, measured". By hand: `vim` and the Codex TUI in the drawer, all but scrolling in Codex.
Not built: the 16-terminal RSS bench of risk 8; the setup card stays plain text; the default tabs from `agent.json`.

**M5. Codex adapter.** `agents/codex.rs` against `codex app-server`.
Check: the adapter test with a transcript recorded from codex-cli; the test also validates the recorded requests against the schema `codex app-server generate-json-schema --experimental` prints, committed as `ade/tests/codex-schema.json`, so a protocol change in a new Codex fails here and not in use. With `codex` on `PATH` a second test fails when the installed Codex prints another schema; the weekly `codex-schema` workflow does the same with the newest Codex from npm.

M5 state on 2026-12-08. Built: `agents/codex.rs` on `codex app-server` (codex-cli 0.174.0), offered as "Codex" in the agent picker when `codex` is on `PATH`. A new thread or a resumed one (`thread/resume` with `excludeTurns`, as ADE keeps its own log); turns with text, images, embedded files and linked files; streamed agent text and reasoning; command output streamed as its last 4 KiB at most every 250 ms, the whole output on completion; file changes with their diffs; approvals of commands, file changes and extra permissions (once, for the session, deny); `requestUserInput` and MCP form questions, secrets masked and kept out of the log; the plan; tokens per turn and the context meter; the title; compaction; errors and notices; the model and effort pickers from `model/list`, the effort defaulting to the model's own when `config.toml` names none; Stop, also before Codex has named the turn; notifications of other threads, such as sub-agents, dropped. Tests: the recorded transcript against the expected events, the committed schema against every recorded and built message and every method the adapter matches, and the installed Codex against the committed schema.
Hand check on the Studio, in a window on its own virtual display: Codex picked in the picker, a prompt, a file change and a command approved, command output streaming, the model and effort pickers, Stop mid-command, a restart that resumed the thread with its memory (screenshots in `/tmp/ade-m5-gui/` of that session). GPT-6-Luna offered no plan tool outside Codex's plan mode, so no plan showed by hand; the transcript test covers `turn/plan/updated`.
Stop interrupts the turn and terminates the background terminals of the turn's running commands: Codex 0.174.0 otherwise keeps them running. A command that waited for approval has no process id in its `item/started`, so Stop lists the thread's terminals (`thread/backgroundTerminals/list`, by item id) and terminates the turn's (`thread/backgroundTerminals/terminate`); terminals of earlier turns, such as a dev server, keep running. Both methods are experimental, so ADE opts into `experimentalApi` and commits the `--experimental` schema; `tests/codex-stop-transcript.jsonl` records an approved command, Stop, and the command gone. Each agent runs in its own process group, and closing it ends the group on a thread (SIGTERM, SIGKILL after 300 ms), so a launcher's binary or a shell's children go with it and the UI thread does not wait.
Not built: `account/*` rate limits and credits (M12).
Codex's plan mode: a mode picker (default, plan) sends `collaborationMode` with every `turn/start`, as the mode sticks to the thread; a resumed thread starts in its own mode. In plan mode Codex 0.175.0 offers no `update_plan` tool either, so no `turn/plan/updated` arrives; its plan streams as a `plan` item (`item/plan/delta`), shown as agent text. `tests/codex-plan-transcript.jsonl` records such a turn.

The ACP bridge, measured 2026-12-08 on the Studio: `@zed-industries/codex-acp` 0.16.0 through the `acp` adapter against `codex app-server` through the `codex` adapter, same account, same scratch harness, start to `Started` over 5 runs, RSS of the agent's process tree.

| | Start | RSS idle | Install | Turns |
| :- | -: | -: | -: | :- |
| `codex app-server` | 127 to 138 ms | 116 to 118 MB | the user's `codex`, 266 MB | approvals, streaming, Stop and resume work |
| `codex-acp` through its Node launcher (Node 26) | 1.67 to 2.74 s (5.7 s cold) | 103 to 106 MB (Node 41 MB) | 180 MB plus Node | every turn fails |
| `codex-acp` binary direct | 1.74 to 2.06 s | 62 to 64 MB | 180 MB | every turn fails |

The bridge embeds its own Codex core instead of running the installed `codex`. That core cannot decode today's model catalog (``unknown variant `max` ``), falls back to built-in models the account may not use ("not supported when using Codex with a ChatGPT account"), and given the current model it answers "requires a newer version of Codex"; the `acp` adapter sees only "Internal error". What ACP carries and the bridge offers: a mode picker (read-only, default, full access), model and effort pickers, slash commands, resume. What it has no place for: `account/*` rate limits and credits, which `codex app-server` sends on every turn. Killing the Node wrapper also left the binary running, before agents ran in their own process group. Decision: keep the native adapter; the bridge lags Codex by its release cycle and costs a Node process and 2 s per start.

**M6. Claude Code adapter.** First verify the stream-json flags and the permission flow on an installed `claude`; if it has no usable stdio interface for permissions, Claude Code stays on the `terminal` adapter and this milestone closes with that written here.
Check: the adapter test with a recorded transcript.

M6 state on 2026-12-08, measured on the Studio (Claude Code 2.1.339 logged in with a claude.ai account, Node 26.14.0). Over SSH the login Keychain is locked and `claude auth status` says `"loggedIn": false`; every run below went through a Ghostty window in the GUI session.
`claude` has a usable stdio interface. `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompt-tool stdio` reads one JSON message per line: a `control_request` of subtype `initialize` answers with the models (each with `supportedEffortLevels`), the commands, the account and `current_permission_mode`; a `{"type":"user",...}` line starts a turn. Output is `system` (`init` with `session_id`), `stream_event` (text, thinking and tool input deltas), `assistant`, `user` (tool results), `rate_limit_event` (`seven_day` utilization and reset time) and one `result` with usage and cost per turn. A tool that needs approval arrives as `control_request` `can_use_tool` with `tool_name`, `input` and `permission_suggestions`; a `control_response` with `{"behavior":"allow","updatedInput":...}` let a Write create the file. `--resume <session_id>` on a new process answered from the same conversation. `--permission-mode` takes `acceptEdits`, `auto`, `bypassPermissions`, `manual`, `dontAsk`, `plan`; `--model` and `--effort` set the pickers.
The bridge covers everything a native adapter would. `@agentclientprotocol/claude-agent-acp` 0.115.1, run through the `acp` adapter with `CLAUDE_CODE_EXECUTABLE` pointing at the installed `claude`: `session/new` lists pickers for model, effort, fast mode and mode (`default`, `acceptEdits`, `plan`, `auto`, `bypassPermissions`, `auto` by default); setting the mode to `default` made a Write ask through `session/request_permission`, answered with `allow-once`; text streams as `agent_message_chunk`; `usage_update` carries the context size, the cost and the rate limit in `_meta["_claude/rateLimit"]`; the title arrives as `session_info_update`; `session/resume` of the same id in a new process answered from the conversation (`Started { resumed: true }`). The bridge also offers fork, list and close. The bridge sends each tool call with `rawInput: {}` and the real input in a later `tool_call_update`, and reports the mode it starts in as `current_mode_update`; the adapter as recorded dropped both, and #306 now carries them (`Event::ToolUpdate.input`, `Event::Mode`), so the bridge needs no change of its own in `acp.rs`. Plan updates are not verified: the bridge's source maps TodoWrite and the Task tools to `plan`, but the recorded session had neither tool.
Its cost: the Node process is 131 MB RSS per session next to 187 to 198 MB for `claude` itself; `initialize` answers in a median 255 ms against 144 ms for bare `claude` and 5 ms for `agent acp`; `session/new` took 0.9 to 1.1 s and a resume 0.5 s. The npm install is 480 MB, 404 MB of it a bundled `claude` binary, and 77 MB with `--omit=optional` when `CLAUDE_CODE_EXECUTABLE` names the installed one.
Decision: ADE uses the bridge. The composer's agent list runs `claude-agent-acp` (it named the old `claude-code-acp` before), and `acp.rs` has the adapter test with the recorded transcript (`tests/claude-acp-transcript.jsonl`, one turn with a permission request, its expected events in `tests/claude-acp-events.jsonl`). No `agents/claude.rs`: the bridge lacks nothing on the list that the recorded turn could show (approvals, streaming, tool input, mode, model and effort pickers, rate limits, resume). A native adapter becomes worth writing only if the 131 MB of Node per session or the need for Node on the user's machine turns out to matter; that is the measured price.

**M7. Splits, palette, notifications.** Tabs in dock panels, drag to an edge to split, pop-out window, chat and terminal of one session side by side, the jump palette (`mod+j`) and the command palette (`mod+k`), command ids with `keybindings.json`, keyboard focus navigation. System notification, sound, Dock badge, the bell, the activity inbox, mute per workspace, `caffeinate` while agents work, screen reader announcements.
Check: the layout survives a restart (written to and read from the index). A test rebinds one command in `keybindings.json` and asserts the new key dispatches it and the old key does not. A notification click after its session moved to another pane still focuses that session. The size gate still passes.
M7 keys (#342): `ade/src/keys.rs` holds `COMMANDS`, one row per command (title, default key, key context, GPUI action); a command's id is its GPUI action name (`ade::NewSession`). `~/.agents/app/keybindings.json` maps an id to a key, or to `null` for none; ids it leaves out keep their default. `keys::write_binding` writes one entry and rebinds it in the running app, with GPUI's `Unbind` on the old key. Next and previous tab step through the tabs of the focused dock group (the diff's group when focus is elsewhere); previous recent tab goes back to the tab a tab command left.
Continue in chat (#349): Claude Code in a terminal starts with `--session-id <uuid>` that ADE picks and keeps as the session's agent session id, and restarts with `--resume` once Claude Code has a transcript for it. When the TUI exits, the composer shows Restart and "Resume in chat"; the latter switches the session to `claude-agent-acp` in the same folder, which loads the same id through `session/load`: the bridge replays the conversation from Claude Code's transcript, and the thread shows that replay in place of the prompts ADE typed into the TUI (`Event::Replay`). Codex in a terminal has no way to be given an id up front, so it gets Restart only. Not built: following a `/clear` or `/resume` inside the TUI, which changes the id without telling ADE.
M7 notifications (#344): a turn that ends or a request the agent waits on posts a system notification (kit `show_system_notification`, `ade/src/notify.rs`) unless its session shows in the active window, with a sound per category (`NSSound`, a system sound name or a file path). The tag is the session id; a click calls `open_id`, so it finds the session wherever it shows then. The Dock badge counts `session::waiting`, the one reading of what waits on the user (needs you, else unread) that the bell and the attention pill read too. Settings: `notifications.finished`, `needsYou`, `finishedSound`, `needsYouSound`, `mutedProjects`; the settings menu toggles both categories and mutes the shown project. A muted session still counts in the badge.
M7 settings (#348): `ade/src/ui/settings.rs` is the settings page, opened from the settings menu or `cmd-,`, in place of the thread. Its pages come from the serialized `Settings::default()`: top-level values under General, one page per top-level object, a field per leaf by its JSON type (switch, number, text, comma list), and a dropdown for an enum key, whose values come from serde's "unknown variant" error. The kit `setting` panel gives the sidebar, search and reset. A scope toggle writes either `settings.json` ("This device") or the shown project's override (`Store::set_key`); each field is marked "Overrides <layer>" or "<value>, from <layer>" in the lookup's order. At device scope a Shortcuts page holds a recorder per command: the next key press, caught by a keystroke interceptor before the bindings, goes through `keys::write_binding`; Escape cancels.
Tabs and splits (#338): `ui/dock.rs` puts the window's panes in one kit `DockArea`: the chat in the center, Diff and Files in the right dock, a tab per terminal in the bottom dock, which replaced the drawer. A tab drags to another group or to a group's edge to split it and keeps its entity, so its state. `DockArea::dump` is the layout as a serializable `DockAreaState`; each terminal tab writes its terminal id into it. A terminal tab draws its own close button, which asks while the process runs. Under each tab strip, but the chat's, `dock::subtitle` is the shown session's folder and branch; in the strip it covered the tabs of a narrow group. The strip ends in a `+` menu (New session, New terminal, Files, the project scripts as quick commands) whose rows are actions dispatched from the pane, so the window runs them as it runs their keys. A right click on a tab title opens `dock::tab_menu`: Copy tab ID (a terminal's id, else the session's), Split right, Split down, Close other tabs; closing several terminals asks once while any runs. The chat, Diff and Files tabs cannot close, so nothing is pinned.
M7 palettes (#341): `ade/src/ui/palette.rs`. Both palettes are kit `command` lists drawn inside the window's view, not in a kit dialog, so a row's action (`OpenSession`, `NewSessionIn`, a `COMMANDS` action) bubbles from the search field to the window's handlers like its key does. The jump palette's chips narrow by status, agent and project; a category shows only with two values or more. The command palette lists the window-wide `COMMANDS` and the settings menu's choices. `mod+/` opens the shortcut sheet, built from `COMMANDS` under `keybindings.json`.
M7 focus and accessibility (#343): `Ade::panes` is the ordered list of pane focus handles that F6 and shift-F6 walk: the sidebar, then the shown tab of each dock group (`dock::shown_panels`, left to right, then the bottom dock), the chat tab as its thread and composer. A new pane joins by adding its handle there; a dock tab joins by itself. A pane a key moved focus into draws `arc::focus_ring`. The sidebar moves a selection with up and down and opens it with enter; the thread scrolls with up, down, home and end. Reduced motion follows macOS's setting at start and on `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`; under it the kit's spinners and shimmers rest and the turn footer's clock stops ticking. The shown session's status (working, starting, needs you, failed) is in the window title, and its changes go to screen readers through a live region node (`live_region` in `main.rs`), which accesskit hands to VoiceOver as an announcement and to UI Automation as a live region change. Linux reads no reduced motion setting yet.
Layout restore (#339): every `DockEvent::LayoutChanged` writes the dump as one `{"kind": "layout", "id": null, "dock": ...}` record to `index.log`, the last one wins; `id: null` makes builds before it keep the record unread instead of listing an empty session. At start `dock::restore` loads it through the kit's panel registry, with the window's chat, diff and files tabs and the shown worktree's terminals; a terminal tab whose terminal is gone is dropped, and a terminal with no tab opens in the bottom dock. Focus is the shown tab of each group; which group holds keyboard focus is not kept. The shown session is not kept either: start still shows the newest one, so another worktree's terminal tabs are dropped.
M7 bell and activity (#345): the title bar's bell shows the badge's count and lists `session::waiting` in a popover, each row a jump to its session, with Mark all read (the unread flags; a session that needs you stays until answered) and Show activity (`mod+shift+i`). The activity page (`ade/src/ui/activity.rs`) lists each session's latest entry, newest first: a request waiting on you, else its last finished or failed turn with its last reply, else its new worktree; unread is what the bell shows. It keeps no data: open sessions answer from their records, the others from a read-only pass over the newest 100 logs off the UI thread. Rows there and in the sidebar take cmd-click and shift-click; the sidebar's selection bar and a picked row's menu run one action for all of them (pin, settle, snooze, archive, mark read or unread), and one undo toast restores every one.
Pop-out (#340): `dock::pop_out` moves a tab's entity out of the main `DockArea` into a second window holding a `DockArea` of its own; closing that window puts the entity back in the dock it left. `cmd-shift-o` pops out the focused tab (the chat when focus is outside the dock); `ctrl-~` floats the shown terminal, opening a shell first. A pop-out is not saved: the layout saved meanwhile lacks the tab, and `dock::restore` puts a missing chat, diff or files tab back in its default dock (a terminal already goes to the bottom dock). Closing a floating terminal's tab closes its window.
Lanes (#338): a session row's context menu has "Open in new lane", and `cmd-enter` in the sidebar opens the selected row in one (`sidebar::OpenSelectedInLane`). A lane (`ui/lane.rs`) is that session's thread and composer as a dock tab in a new group of the center, right of the last lane or of the chat. The window title, Diff, Files and the terminals stay with the chat's session; a lane's composer acts as the chat's does, on its own session: `mod+enter` and `mod+alt+enter` there show the next or a new session in that lane, skipping sessions the chat or a lane shows. A lane's tab has the `+` menu and the tab context menu of the other tabs (Copy tab ID copies the session id; Close other tabs closes lanes and terminals), and `mod+w` (Close tab) closes the focused lane or terminal. Beside a lane the chat draws the same tab row and folder line a lane does, so both threads start at one height; the kit's dock toggle stays off every tab row, the window's title bar has the toggles. A session shows in one place: opening in a lane the session the chat or a lane already shows focuses that composer instead, and showing a lane's session in the chat (a row click, the palette, a notification) closes its lane. The lane's close button, or deleting its session, closes it; closing saves its draft and hides the session, as switching the chat away does. A lane does not pop out. Each lane saves its session id in the layout, and `dock::restore` rebuilds it after a restart; a lane of the session the chat shows at start, or of a deleted one, is dropped.
T3 chrome (replaces the M7 rail and status bar): the window follows T3 Code's layout. No window-wide title bar: the sidebar's 52 pt header holds the traffic lights, the sidebar toggle and back and forward through the sessions shown (`mod+[`, `mod+]`); the panes' 52 pt top bar holds the project, the title as a menu (Rename, Regenerate title, Copy session ID, Archive; a click no longer starts a rename), the branch and PR, and the tool-call, details, terminal and panel toggles. With the sidebar hidden the top bar takes its buttons. Surfaces are flat: no inset card, the sidebar and the panes on `#101010` with one hairline, the system UI font instead of Inter. The sidebar has a search field, a project filter menu (which also holds Group by project, the filter chips, saved views and New scratch session) and New session; rows are three lines (project and age, title, status or current tool and agent); the list is flat by default with Settled and Snoozed folded at the bottom. Its footer holds the settings menu, Projects, the bell (which took the attention pill's count and list) and keep-awake; `rail` and `rail_hidden` are gone from `settings.json`. A finished turn is headed by a "Worked for N s" row with its tokens and cost; while it runs the row stays at the bottom. The thread details card (place, Open in, branch and PR, changes) sits over the chat's top right; closing it is remembered as `thread_details: false`. Until its first prompt a session stays centered under "What should we build in <project>?", with the workspace and start-from pickers under the box and the worktree's steps on one status line; after it those pickers are gone, and the agent and the mode live only in the model menu. The diff pane has one 36 pt toolbar: the summary, base -> branch, Send comments, then find, refresh, split and whitespace as icons and Merge and Discard under More; the right panel draws no path line, the details card shows the folder.
Agent in the model menu (as T3 Code 0.1.15): the separate Agent picker is gone; the model menu's rail lists the agents on `PATH`, one mark each, and one terminal mark for the agents that run in their own TUI (Claude Code and Codex in a terminal), whose column lists those agents instead of models. Picking another agent's model switches the session to that agent, then sets that model once the agent lists its models (`Session::switch_agent`; a model it no longer offers leaves a notice). T3 locks a started thread to its provider unless the provider can hand the thread off (`deriveLockedProvider`, `supportsProviderSwitchingViaHandoff`) and disables the others with "<provider> is unavailable in this thread. Start a new thread to switch providers." ADE has no handoff (mechanic 16, M9), so after the first prompt the other agents' marks are disabled with the same line. Decision for an agent that is not running: ADE knows its models only from the agent, so selecting its mark starts it once in the session's folder (`agents::models`: a new session, its pickers read, closed) and its column says "Starting <agent> to list its models" until they come. No list is stored, so none can be stale; the cost is one start per mark selected per menu opening (about 0.1 s for Codex, 1 s for the Claude Code bridge, measured in M5 and M6).

Favorites and the bottom row of the model menu (as T3 Code 0.1.15): a star on a model row (on hover and on the highlighted row, `mod+d`, or the row's context menu) adds the model to `favorite_models` in `settings.json` as `<agent>/<model id>`, so the settings page lists it; the rail's first mark, a star, lists the favorites of every agent, "No favorites yet" when there are none. Picking a favorite of another agent follows the switch rule above. A favorite of an agent whose models are not listed shows by its id and starts that agent once to name it. Under the columns one row holds what the running agent offers, each control in one place: its `speed` option (Claude Code's fast mode) as Standard and Fast, each of its other on/off options (Claude Code's ultracode) as a switch, and on the right its mode (Claude Code's permission modes, Codex's collaboration modes) as a menu, which left the efforts column. Codex's service tiers and approval policy are not ADE options yet, so a Codex session shows only the mode there. The agent marks follow T3: Claude's starburst in its orange for Claude Code, OpenAI's mark for Codex, ADE's own mark for agent, the terminal icon for the agents in a terminal.

M7 chrome (#347): the app rail (`ui/rail.rs`) lists the pages that exist, Sessions, Projects, Activity and Settings; a drag reorders them (`rail` in `settings.json`), its context menu or the settings menu hides it (`rail_hidden`). The status bar (`ui/status.rs`) has keep-awake, which shows while `caffeinate` runs and turns `keep_awake` off or on, and the attention pill: the count of `session::waiting`, a click lists them under "Needs you" and "Finished", a pick opens one. A sidebar row's hover card shows the project, branch, pull request with its checks (`gh pr view`, read when the card opens) and, for a session opened in this run, the last reply. Status, agent and project chips filter the list; a filter set is saved as a view (`views`). Files dropped on a row open that session with them attached. The chat tab's title has the same card as its session's row; a terminal tab's shows the folder the shell last reported (OSC 7), else the one it started in.

**M8. Package.** `.app` bundle, icon, codesign, notarize, zip, release job, the `agent://` URL scheme for prompt links, the first-run pane, auto update from a signed manifest.
Check: the zip is under 7 MB; the app launches on a Mac without the repo. `open 'agent://new?prompt=hi'` opens a draft with that text and sends nothing. An update test swaps in a build with a wrong signature and asserts it is refused.
M8 state: the update is trusted by the `.app`'s own Developer ID signature (team N529W98U62, bundle id `com.rokartur.agent`, `ade/src/update.rs`), not by a separately signed manifest: the same guarantee with no second private key to keep. The manifest is the latest GitHub release. Done: signing, the URL scheme, the first-run pane, the update with its refusal tests, the `app` release job that attaches `Agent.zip` after the CLI release. Waits on secrets: notarization and a launch on a Mac with Gatekeeper on; the `app` job skips with a notice until `DEVELOPER_ID_P12` is set.

**M9. Many agents together.** A `parent` field on the session. Subagent cards and timelines, delegated child sessions, side chat (`mod+shift+s`, or a prompt that starts with `/btw` or `/side`), fork with a full copy or a summary, rewind, portable handoff (mechanic 16), the review agent, `@` threads, the coordinator with its crew, its folder (`AGENTS.md`, `CREW.md`, `NOTES.md`, `reports/`), task records with dependencies and decision gates, the Overview tab. Sessions of `agent` reach this through the tools they already have, `StartSession`, `SendMessage`, `ListAgents` and `TaskStop` (ADR 0004); other agents through `agent` subcommands that talk to the same sessions.
Check: a test with fake agents: a coordinator starts two crew sessions, each reports, and the coordinator's log holds both reports and one "needs you" record for the gate. Stopping the coordinator stops both. A child started under mode "ask" cannot be created with "full access". A handoff of a 200,000-token thread sends at most 16,000 tokens.

**M10. Wake events and automations.** The `Wake` record, the "waiting" status with the event it names, the activity bar with stop buttons, the PR page from `gh` (checks, reviews, merge menu, stack chip), PR ownership, react, keep as context or ignore per event kind, schedules with cron fields (mechanic 20), issues from `gh issue`.
Check: a test with a fake `gh` on `PATH`: a session waits on checks, the fake flips to failed, the session receives one prompt with the failing check. With "ignore" set it receives none. A schedule due during a crash runs once after restart, not twice. Idle CPU with 5 open watches stays under the budget.

**M11. Files and editor.** File tree with live git status (mechanic 14), quick open (`mod+p`), the kit editor with autosave and conflict detection, a reduced `syntect` syntax set for the editor and the diff, blame, markdown preview, image viewer.
Check: the cost of the editor and of `syntect` is in "Baseline" before either is linked, and the size gate passes at the raised limit. A test changes a file on disk while its buffer is dirty and asserts neither side is lost. The watcher test removes the watched root and asserts a clean close.
M11 state: done. A Markdown file opens as a preview; a comment on one of its blocks joins the session's diff comments and goes out in the same prompt. Left out: format on save (no per-project `format` command yet) and a viewer for text over the editor's 4 MB limit, which opens in the system app.

**M12. Agents and accounts.** Detection of agent CLIs and the ACP Registry list, command, arguments and environment per agent, accounts with one config directory each, rate limits where the protocol reports them, the usage page, MCP servers passed to every session, the skills list, import of provider session history, secrets from Keychain and `op`.
Check: a test starts two sessions under two accounts and asserts each process got its own config directory. A secret entered in the private card is absent from the session log (a grep over the file). The usage page totals equal a hand count over a fixture of three session logs.

M12 state: built. The Agents settings page lists the 14 known agents, installed or with their install and sign-in commands, each with command, arguments, variables, mode, accent and accounts; an account is a config directory under `~/.agents/app/accounts/<agent>/<account>` (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`). The login shell's environment reaches agents started from Finder. MCP servers go to every `session/new`, http and sse only to agents that advertise them. Rate limits come from Codex `account/rateLimits/updated` and the Claude bridge's `_claude/rateLimit`. `ui/usage.rs` and `ui/history.rs` (Claude Code and Codex sessions, without their tool calls) are pages. Variables read `keychain:<service>` and `op://` at each agent start. A repo's `agent.json` cannot set `agents`, `env` or `mcp_servers`.

**M13. Headless, CLI and remote.** The window attaches to sessions that run in `agent serve` (ADR 0001) and resumes by `seq` (mechanic 6), so a session outlives the window. ADR 0001 sends terminal frames, not events: this milestone starts with an ADR for an event stream on the session server's socket, because the structured chat needs events. Then the scripting subcommands of `agent`, sessions on other machines over the tailnet with additive allows (ADR 0002, mechanics 18, 19), and moving a thread between machines with `git bundle`. Probe: the thread view built for wasm from the kit's web target, served by `agent serve`. Decided 2026-12-11 (#395): the wasm client is dropped. The probe (#310) is 4.98 MB gzip before the first frame and was never run in a browser; with the event stream of ADR 0006 a browser or phone needs only a page that `agent serve` already knows how to serve (ADR 0003) and that draws those lines, without a 5 MB runtime ahead of it.
Check: kill the window while a session streams, reopen, and the thread has every event exactly once. A moved thread arrives with the same `git status --porcelain` and the same `HEAD`. The wasm probe's download size is in "Baseline" before any client work starts (done: 4.98 MB gzip, the client dropped).

**M14. Browser, design mode, dictation.** `wry` (system WKWebView, 0.10 MB; the kit has no `webview` feature at 0.13.0) as a tab, preview of a port the worktree's processes listen on, design mode, HTML renders inline, window snap shot into the draft, dictation through the kit's `speech` feature.
Check: the cost of `wry` and of `speech` is in "Baseline" first. With no browser tab open, RSS and idle CPU equal the numbers without the feature. A design-mode click on a fixture page yields a prompt attachment with the element's selector, computed styles and a screenshot.

**M15. Themes, policy, upkeep.** Light and dark themes, import of VS Code and Ghostty themes, the managed policy file, the diagnostics page and the triage prompt, localization.
Check: a policy file that caps the mode at "ask" makes the "full access" choice unavailable and a session start with it fail. An imported theme passes a contrast check on text against background.

## Later, each with its measured cost first

- **Search across sessions.** Built (#409) without SQLite: `mod+shift+j` ("Search the sessions") scans every session's prompts and replies, closed ones too, and Enter shows the picked one. Cost in "Baseline", after the store bench.
- **Multi-repo projects** (aligned worktrees, one diff view, a PR rollup). Decided (#410):
  - The list of repos lives in the project's entry in `settings.json`, as `"repos": [path, ..]`, beside the project's other overrides. Paths are this computer's, so not in a repo's `agent.json`; the index keeps only session records.
  - The agent runs in a session folder that is not a repo: it holds one worktree per repo, named by the repo's folder, each on the session's branch. ACP's one cwd is that folder.
  - The diff pane reads each worktree as today and shows one tree with a top folder per repo; stage, commit and push act on the repo of the file or folder. The rollup is one PR per repo with changes, each body linking the others, and the title bar shows one PR button whose state is the worst of them.
- **Sparse checkout and submodule policy** for new worktrees, passed to `git`. Built (#411): `worktree.sparse` in `agent.json` lists the directories a new worktree checks out in git's cone mode (`worktree add --no-checkout`, `sparse-checkout set --cone`, `read-tree -mu HEAD`); `worktree.submodules` is `none` (the default, as `git worktree add` leaves them), `init` or `recursive`. A failed submodule update is a step in the thread, not a failed creation.
- **Linux and Windows.** gpui-fast, libghostty-vt and portable-pty support both. macOS arm64 first; each platform gets its own size budget. Linux built (#412): the `x11` kit feature beside Wayland, `--bench-start` through `/proc`, and the `linux` CI job ("Baseline", Linux). Windows built (#480, "Baseline", Windows): job objects end scripts and agents with their children (#433), `ade.sock` and peer cards over AF_UNIX as `agent` speaks it (#481), the local time zone, the animation setting and the stderr log (#482), and a zip signed with ADE's own Ed25519 key that the update checks, no Authenticode, so SmartScreen warns on first start (#483). Status announcements go out through the live region (#486): NVDA in a Windows 11 VM reads them. Narrator was checked on the Tauri app only (`plans/ade-t3-evidence/screen-readers513.md`). A UI Automation notification raised on the window's host provider reached no client, NVDA included.

Not planned: see "Not planned, with the reason" under "Feature inventory".

## Risks

Each risk has a plan and a check that can fail. Ordered by what it costs if it fires; the first three are in the code or the measurements today.

1. **The store deletes records an older build cannot read.** `parse` stops at the first record whose JSON fails to deserialize and `Log::open` truncates the file there (`ade/src/store.rs:63`, `:29`). A record with a valid checksum is not torn: it is an `Event` variant from a newer ADE. Open a newer log with an older build (a rollback after a bad update, M8) and that record and every record after it are gone, in `index.log` too. Serde defaults cover new fields, not new variants.
   Done 2026-12-08: a record with a valid checksum that does not deserialize is skipped and kept in the file; the index rewrite copies such records through as raw bytes. Any cut first copies the file to `<name>.corrupt`, since a corrupt length field in the middle looks the same as a torn tail. Tests: `a_record_this_build_cannot_read_is_skipped_and_kept`, `a_corrupt_record_mid_file_is_copied_aside_before_the_cut`, `compaction_keeps_index_records_this_build_cannot_read`.
   Left: a fixture log per released format version under `ade/tests/fixtures/store/` that must still open; it starts with the first release (M8).
2. **No budget fails in CI.** "Budgets" says each one fails in CI, but `ci.yml` runs only `cli/`. Plan: one `ade` job on `macos-latest`: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, `scripts/size.sh`. Benches stay on the Studio: a shared runner is too noisy for frame and start numbers. Check: a PR that sets `ADE_MAX_BINARY_MB=9` in the job goes red. Before M3.
3. **The frame budget has no headroom and retention does not pay.** M2 measured p95 7.84 to 8.46 ms against 8.3 ms, and retention on is slower than off. Plan: build `scripts/bench.sh <refA> <refB>` (mechanic 17) first, then profile `--bench-streams` with retention on (Instruments Time Profiler on the Studio) and fix the top cost; if retention stays slower after that, turn it off and write the numbers here. Check: `scripts/bench.sh` A/A shows the noise floor; the M2 check (p95 under budget with 10% margin, retention on better than off) passes. Closes M2.
   Done 2026-12-08: the top cost was views that read a session in `render` (see "M2, measured"); `scripts/bench.sh` A/A and on against off are in "M2, closed". Retention stays on.
4. **Nine parts are not measured yet**: SQLite in the window, the editor, `syntect`, `webview`, `speech`, the wasm client, and the time and memory of M9, M10 and M13. Plan: six of them are a binary delta and cost one Studio session now: build `ade` once per kit feature (`syntect`, `webview`, `speech`, the editor component), once with `rusqlite`, and the wasm probe, and write the rows into "The parts added to the window". The time and memory of M9, M10 and M13 can only be measured when they exist; each milestone's check already reruns the benches. Check: the table has the six rows and the sum against the post-M8 goal. Before M3.
   Done 2026-12-08: SQLite in the window, the editor, `syntect`, `webview` (as `wry`), `speech` and the wasm client are measured, see "The parts added to the window". After M8 the size goal has no number ("Budgets": no ceiling, small for the number of features). The planned set (reduced `syntect`, editor, `wry`; `speech` is already on) takes the window from 12.86 to 13.30 MB; `rusqlite` would add 1.04 MB to 14.34 MB, past the lifted 14 MB limit. Deltas were measured one at a time, not together. Per the rule in "Budgets": reduced `syntect` ships on (editor and diff use it daily); the kit's full set does not ship, so M11 needs its own highlighter or a kit option for the set. The editor ships on. `wry` ships on, 0.10 MB. `rusqlite` stays out while the store is the own log; added later, it goes behind an off-by-default feature. The wasm client is not in the window binary: no feature, but at 4.98 MB gzip it is a separate download, not embedded in `agent`; M13 dropped it for an HTML page over the event stream.
   Left: the time and memory of M9, M10 and M13.
5. **Three protocols that ADE does not own.** Codex's app-server is marked experimental and Claude Code has no stdio protocol of its own, only stream-json. Zed publishes ACP bridges for both (`@zed-industries/codex-acp` 0.16.0, `@agentclientprotocol/claude-agent-acp` 0.115.1 on npm, 2026-12-08), which turns both agents into the `acp` adapter ADE already has. Plan: M5 and M6 start by running each bridge through the `acp` adapter; a native adapter is written only for what the bridge lacks (Codex `account/*` rate limits for M12), and the bridge's Node runtime is weighed against that. A weekly scheduled CI job runs `codex app-server generate-json-schema` from the newest Codex and diffs it against the committed schema. Check: the weekly job fails on a changed schema; the recorded-transcript tests stay. The `terminal` adapter remains the fallback. M5 outcome: the Codex bridge fails every turn and starts in 1.7 to 2.7 s against 0.13 s, so Codex stays native; see "M5 state". M6 outcome: the Claude Code bridge works through the `acp` adapter, so Claude Code needs no native adapter; see "M6 state".
6. **gpui-fast, gpui-kit and libghostty-vt are young** (0.1.24, 1.1.0, and a pre-1.0 C API whose bindings move with a pinned Ghostty commit), maintained by Longbridge and Uzaaft. Plan: `gpui-kit = "=1.1.0"`, the git revision for libghostty-rs, `--locked` everywhere. An upgrade is its own PR that changes only the version, with `scripts/size.sh` and `scripts/bench.sh main HEAD` output in its description. A fix ADE needs upstream goes as an upstream PR plus a `[patch]` to a fork until it lands; a fork that lives past one release is a decision for this file. Check: the CI job's `--locked` fails on a lockfile drift.
7. **Zig must match the pinned Ghostty commit.** Homebrew's `zig` (0.17.1 on the MacBook) moves with `brew upgrade`. Plan: `brew pin zig` on the MacBook and the Studio; CI installs the exact version (`mlugg/setup-zig` with `version: 0.17.1`); `scripts/size.sh` fails when `zig version` differs from the version written next to the libghostty-rs revision in `Cargo.toml`. The `ZIG` variable of `libghostty-vt-sys` points a build at another Zig without touching `PATH`. Check: `ZIG=/bin/echo scripts/size.sh` fails with the version message. M4.
8. **RSS with terminals is not measured.** 93.5 MB of the 200 MB budget is the empty window; 8 sessions with two terminals each at 5,000 lines of scrollback may hold more than the rest. Plan: the M4 bench opens 16 terminals with full scrollback and reports RSS. If it breaks the budget, a terminal that is not shown for 10 minutes drops its `libghostty-vt` state and keeps only the bytes on disk; showing it again replays up to 8 MiB off the UI thread (about 33 ms at 245 MB/s). Check: RSS under budget in the M4 bench. M4.
   Done 2026-12-09 (#333): 16 parsed terminals peak at 203.8 MB, over 200 MB, so a kept terminal not shown for 10 minutes now drops its `libghostty-vt` state and parses its disk back on its own thread when shown: 120.9 MB with one session shown, 24 ms to parse 5,207 lines back. See "Terminal RSS, measured 2026-12-09". Test: `a_hidden_terminal_drops_its_scrollback_and_parses_it_back_when_shown`.
9. **509 crates come with the kit** whether ADE uses them or not. LTO drops unused code, and the 9.30 MB baseline already includes what survives. `scripts/size.sh` fails above 540 crates. If the budget gets tight, run `cargo bloat` before cutting anything; a fork of the kit is the last resort.
10. **The inventory is 15 milestones.** M1 to M8 are a complete ADE for one machine. Plan: M9 starts only after M8 has been the daily driver for two weeks, and the order of M9 to M15 is set then by what was missed, not by this list. None after M8 may slow the start, the frame or the idle CPU of a user who does not use it: its check reruns those three benches.

## Decisions

- Name of the app: Agent (`Agent.app`). The crate stays in `ade/`; M8 names its binary `Agent` inside the bundle.
- No new binary on `PATH`: `serve`, `hook`, `status` and the scripting commands are subcommands of the existing `agent`. The cost: the app checks the `agent` version at start.
- Store: the own log.
- Size: no fixed ceiling after M8, see "Budgets".
- Location: `ade/` stays in this repo. It has versions and releases of its own, tagged `ade-vX.Y.Z`; the CLI's are `vX.Y.Z`.
