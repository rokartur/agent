---
status: accepted
---

# ADE brings its own agent

The owner decided on 2026-12-29 that ADE and the `agent` CLI are two products with similar features. Until then ADE ran the `agent` it found on `PATH`, as it runs any agent that speaks ACP: without the CLI it could do nothing, and an old CLI held it back.

**One engine, two programs.** `cli/` is a library with a `main` of one line. `ade/agent` builds the program `ade-agent` from the same library, and every package of ADE has it beside the app. ADE starts it for every command line that begins with `agent`, so saved sessions, settings and the sessions of older versions stay as they are. A new feature of the engine is in both programs; what belongs to a terminal stays in the CLI and what belongs to a window in ADE.

**The CLI is a program of its own.** ADE neither needs nor starts it. It is still listed under About while it is on `PATH`, because ADE can update it there. Both keep their accounts, settings and sessions in `~/.agents`, so a session of one opens in the other.

**A process for each session, as before** (ADR 0001): a session has its own working directory and environment, outlives the window, and takes nothing with it when it fails. Between the window and its agent run the events of ADR 0006. ACP stays for the agents of others.

**It runs from a copy**, `~/.agents/app/engine/ade-agent`, made at the first start of each build. Sessions go on while the app updates, the listener starts at login, macOS may run a downloaded app from a folder that goes away, and Windows moves no folder a program runs from. `ade-agent` never updates itself: only the CLI's release builds do.

**Its command-line tools come along**: ripgrep, fd, jq and Blood's versions, pinned in `ade/scripts/tools.sh` and copied beside the engine's copy. Blood's are left out where they do not start.

## Considered options

- The engine linked into the app's own program: one file less, but each session would load the frameworks of a window, and with fat link times.
- The engine in the app's process: its sessions share a working directory, an environment and a crash, and end with the window.
- The CLI inside the package under its own name: it would be the CLI again, and the setting that puts the CLI on `PATH` would install ADE's.
