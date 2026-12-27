---
status: superseded by ADR-0011
---

# ADE runs on one Chromium on every OS, through Tauri's CEF runtime

ADE is rewritten from gpui to a web UI (React, `@rokartur/ui`) in a Tauri window on `tauri-runtime-cef`, which bundles Chromium. The Rust core (`ade-core`) stays in the app process and talks to the page over Tauri's IPC. This reverses "One binary, no Electron, no bundled browser" and "Not planned: Chromium" in `plans/ade.md`.

> 2026-12-26: the rewrite is complete. The gpui app ended with v0.1.138 and is out of the repository (#517); its code is in that tag.

What it buys:

- One engine to write, test and debug for: the same CSS and the same JS on macOS, Windows and Linux.
- One end-to-end suite over CDP instead of three.
- Screen reader support from Chromium on every OS, in place of per-OS code (`a11y.rs`, #486).
- The web UI stack (`@rokartur/ui`, React) in place of a fork of gpui-kit.

What it costs, measured by the spike (#491, branch `spike-tauri-cef`) against the gpui build:

| | gpui ADE | Tauri on CEF, Studio M1 Max |
|---|---|---|
| download | zip 6.2 to 8.1 MB | dmg 139.4 MB (Windows setup.exe 122.8 MB, Linux deb 134.8 MB) |
| installed | binary 12.7 MB (arm64) | .app 325 MB |
| start to first paint | 147 to 159 ms | 440 to 463 ms |
| idle RSS | 93.5 MB | 709 to 716 MB over 6 processes |
| CPU per 60 s idle | under 0.1 s | 1.6 to 2.2 s |
| frame while 8 sessions stream | p95 under 7.5 ms | interval p95 9.1 to 9.3 ms at 120 Hz, no dropped frames |

The Tauri runtime for CEF is alpha (`tauri` 3.0.0-alpha, `tauri-runtime-cef` pinned by git revision). The port starts now. The first release waits for these upstream bugs to be fixed: tauri-apps/tauri#16431 (no Chromium sandbox on Windows), #16189 (an idle app keeps one core busy on Linux), and #16251 and #16351 (keyboard input lost on Linux). The web app reaches the core through one IPC module (#496), so the shell can change without touching the UI.

## Considered options

- Tauri 2 on the system web views: about 10 MB and budgets close to gpui's. But it is three engines (WKWebView, WebView2, WebKitGTK), three sets of CSS and JS bugs, three test suites, and WebKitGTK's rendering and accessibility on Linux.
- Electron: the same Chromium and so the same size and memory, and a mature platform: sandbox on Windows, Linux keyboard input, AppImage. But it adds a Node runtime, and the Rust core becomes a sidecar process or a native module. It stays the fallback if `tauri-runtime-cef` stalls before release.
- Keep gpui: the smallest and fastest. But every surface, the accessibility tree and the Windows and Linux ports are ADE's own code on a retained-mode fork.

## 2026-12-26: the first beta ships before two of those fixes

`v0.2.0-beta.1` does not wait for upstream any longer. The owner chose, on 2026-12-26, to ship it as a pre-release rather than fork `tauri-runtime-cef`:

- Linux needs no upstream fix: `ade/tauri/src/linux_window/` gives the keyboard back to Chromium and stops the idle loop (`plans/ade-t3-evidence/linux-window.md`: 0.58 s of CPU per idle minute against 60.06 s without it).
- Windows runs without Chromium's sandbox: tauri-apps/tauri#16431 is still open. One renderer bug, reached by a page in the browser tab or an agent's HTML, runs code as the user there; on macOS and Linux an attacker still needs a sandbox escape.
- `tauri-runtime-cef` 3.0.0-alpha.8 pins `cef` to `=156.6.1`, CEF 156.0.30 with Chromium 156.0.8078.96 of 2026-11-09. The app compiles against it, and the package carries the newest CEF of the same branch: `cef_build` in `ade/scripts/package-tauri.sh`, today 156.0.35 with Chromium 156.0.8078.149. A CEF branch keeps one API: both builds have the same `CEF_API_HASH_15600` and exports on all three systems, and the app does not start on a CEF without that API.
- Extended Stable 156 got 354 security fixes since 2026-11-09. The package misses the 26 of 156.0.8078.157 and .159 (2 Critical, 20 High, none exploited in the wild) until CEF publishes a build with them.

Extended Stable moves on to 160, due on 2027-01-05, and the fixes for 156 end with that. The first release that is not a pre-release waits for a `tauri-runtime-cef` on a branch Chromium still fixes, which the CEF updates workflow reports in #733, and for #16431.
