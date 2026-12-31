---
status: superseded by ADR-0013
---

# ADE is a native gpui app again

The owner decided on 2026-12-27 that the desktop app goes back to gpui: `gpui-kit` on `gpui-fast`, with every function of the Tauri app, the same data and the same look. This reverses ADR 0008. The web app of the window (`ade/web`, React) and its shell (`ade/tauri`, CEF) go; the page phones and browsers get stays a web page, because that is what a phone opens.

**Three crates.** `ade-core` stays as it was. `ade/host` is what the Tauri app did beside its page: agents, terminals, linked computers, client access, bots, updates. It knows no toolkit: it asks its shell for windows, menus and dialogs through `ade_host::shell`, and tells it what happened with the same events the page heard. `ade` draws. The files in `~/.agents/app`, the URL schemes, the identifiers, the command line and the package's names are the Tauri app's, so an installed copy updates into this one and back. What the page kept in Chromium's local storage (the window's layout, drafts, this window's settings) is read once from there.

**The look.** The web interface is the specification, measured and not remembered: during the port a harness ran the same scenes in the last Tauri builds (0.1.163 and 0.1.165) and in this app and compared the pictures, still and frame by frame. It is in the history as `ade/web/look`. Tokens, fonts and sizes come from the same style sheets. What the toolkit could not do and CSS does was added to the copy of it in `ade/vendor`, whose README lists it; without the Metal renderer some of it is simpler: things fade one by one and nothing blurs.

Three things differ from the web interface because the owner asked for them: settings, usage and files from links open in dialogs over the window as in T3 Code, a thread's status in the sidebar is an icon for each state instead of a colored dot, and the least and greatest sizes of the window, the sidebar and the terminal are T3 Code's.

**The browser tab** and an agent's HTML pages are system web views: WKWebView, WebView2 and WebKitGTK. The app itself no longer depends on an engine, so an engine's bug is a bug of that tab and not of the window, and the operating system ships the engine's security fixes. That was the largest running cost of ADR 0008: CEF had to be raised by hand for each Chromium release, and `tauri-runtime-cef` pinned a branch whose fixes end in January 2027.

**The engine is vendored.** `ade/vendor/gpui-fast` and `gpui-fast-apple` are 0.1.24 with a few changes of ours, each marked in the code and listed in `ade/vendor/README.md`. `gpui-kit` comes from the owner's fork at one revision.

## Measured

`ade/scripts/bench.sh` on the Studio (M1 Max, 120 Hz), the last Tauri builds (0.1.163 and 0.1.165) against this app, medians of two rounds. The budgets of ADR 0008 stay.

| | Tauri on CEF | gpui | budget |
|---|---|---|---|
| start to first paint | 766 ms | 360 ms | 510 ms |
| CPU while idle | 3.09 s | 0.06 s | 2.4 s |
| frame while 8 sessions stream, p95 | 9.9 ms | 8.4 ms | 10.2 ms |
| memory with 8 sessions | 927 MB | 144 MB | 1000 MB |
| frame under a terminal flood, p95 | 9.9 ms | 8.9 ms | 10.2 ms |
| key to its echo, p95 | 6.9 ms | 9.8 ms | 11.1 ms |
| memory with 16 full terminals | 1132 MB | 235 MB | 1150 MB |
| download, macOS | 140 MB | 69 MB | |

## What it costs

- Three web engines behind the browser tab. A page can look different on each, and what CDP gave an agent in the browser now goes through each system's own calls.
- A second presentation of the same controls: `@rokartur/ui` for the phone page, `ade/src/ui/kit` for the app. A change of the design is made twice.
- Two forks to carry, of the kit and of the engine.
- Accessibility goes through AccessKit and our own labels and roles instead of Chromium's.

## Considered options

- Stay on CEF: 26 fixes behind at the first beta, no sandbox on Windows, 140 MB to download for each of several releases a day.
- Tauri on system web views: the size goes, but the whole window then depends on three engines, not one tab.
