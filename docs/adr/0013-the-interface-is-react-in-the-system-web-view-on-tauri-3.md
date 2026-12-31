---
status: accepted
---

# The interface is React in the system web view, on Tauri 3

The owner decided on 2026-12-31 that the desktop app leaves gpui: its window is again the React interface of `ade/web`, in a Tauri 3 window on the web view the operating system ships. This reverses ADR 0011. It does not bring back ADR 0008: the runtime is `tauri-runtime-wry` (WKWebView on macOS, WebView2 on Windows, WebKitGTK on Linux), and no Chromium comes with the app. Colors and styles stay as they are, and every control and view has to behave as one of a native app does.

**The crates.** `ade-core` and `ade/host` stay. The host's functions carry `#[tauri::command]` themselves, so there is no second layer between the page and the host. `ade` is the shell: windows, menus, the Dock, the pages of the browser tab. `ade/web` is the interface, written with `@rokartur/ui`, and holds the page phones get too. What gpui gained since the web interface was left is ported back into it. `ade/vendor`, the fork of the kit and the gpui sources are gone.

**The package.** `bun run build` in `ade/web`, then `cargo build --release --features custom-protocol`, which puts the page into the executable, then `ade/scripts/package.sh`. The Tauri CLI and its bundlers have no part in it. The archives, the identifiers, the executable's name and the signed update manifest (ADR 0007) are as they were, so an installed copy updates into this one. Without `custom-protocol` the window loads Vite's dev server, and cargo needs no built page: that is how CI and the gate run clippy and the tests.

**The web view belongs to the system.**

- macOS brings WKWebView and its fixes. The app needs no `allow-jit` entitlement: JavaScript runs in WebKit's own processes.
- Windows 11 brings WebView2 and keeps it up to date. A Windows 10 may lack it, so the installer `Agent.exe` gets Microsoft's bootstrapper when the runtime is missing.
- On Linux `Agent.deb` and `Agent.rpm` depend on WebKitGTK 4.1. The AppImage and the archive use the one that is installed.

**Three engines, one page.** The page is written for Safari 16.4 and later, the oldest engine Vite and Tailwind build for, and for the WebKitGTK of Ubuntu 24.04. A Chromium-only API or style is not used, and one that WebKit got later needs a look that works without it. A difference between the engines is solved in the page's own code, not with a second look.

**As in a native app.** The page must not show that it is one:

- Text is selected where it is content: messages, code, a field. Buttons, labels, rows and tabs are not selected, and the pointer over them stays an arrow.
- A right click opens the app's menu or, in a field, the system's text commands. The web view's own menu with Reload and Back never shows.
- The keys of a browser do nothing by themselves: no reload, no page zoom, no history by a key, a swipe or the mouse's side buttons.
- The window does not bounce or scroll as a whole. Panels scroll in themselves, with the system's scroll bars.
- Fields have the system's editing keys, undo, input methods and dictation, and complete or correct nothing on their own.
- Selects, menus and popovers open on press, take the arrows, typed letters, Enter and Escape, and give the focus back.
- The title bar drags the window and a double click zooms it. Links open where the settings say and never replace the interface; a file dropped outside a target is not opened.
- The window appears with its first frame painted in the theme's background, without a white flash, and follows the system's appearance, accent, and reduced motion and transparency.

**No end-to-end tests.** The owner ruled them out. Rust and vitest tests check the parts, and CI starts every package and its installed copy once and waits for the first frame.

## What it buys

- One interface to change instead of two: the window and the phone's page share `@rokartur/ui`, its tokens and most of the code.
- No fork of an interface engine and of a kit to carry.
- The web view's accessibility, text layout, input methods and editing instead of our own.
- Security fixes of the engine from the system, which was the largest running cost of ADR 0008, and no Chromium in the download.

## What it costs

- The whole window depends on three engines, not the browser tab alone as in ADR 0011. A bug of one system's engine is a bug of the app there, and its version is not ours to choose.
- More memory and a slower start than gpui: ADR 0011 measured 144 MB with 8 sessions and 360 ms, without a web view. The budgets of ADR 0008 stay the limit, checked by `ade/scripts/bench.sh`. This build is not measured yet.
- Tauri 3 is an alpha, so its crates are pinned to exact versions and raised on purpose.
- WebKit has no DevTools protocol over a port, so nothing outside drives the window as CDP did.

## Considered options

- Stay on gpui: the fastest and the smallest in memory, but each change of the design is made twice, and text, fields, menus and accessibility are our own code on a fork.
- Tauri on CEF, as in ADR 0008: one engine everywhere, but 140 MB to download, a Chromium to raise by hand for each security release, and no sandbox on Windows.
- Electron: the same Chromium and size, with a Node runtime beside the Rust host.
