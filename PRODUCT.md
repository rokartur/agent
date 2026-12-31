# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Programmers who already pay for one or more AI subscriptions (Claude, ChatGPT, GitHub Copilot) and use a coding agent for hours a day. They arrive at agent.rokartur.com from GitHub, a post or a link in the terminal, and want to know in seconds what it is, how it differs from Claude Code, and how to install it.

## Product Purpose

Agent is a coding agent that runs on the accounts a person already pays for. It is two products with one engine:

- **`agent`**, the CLI: one Rust binary with a terminal UI.
- **Agent**, the desktop app: one window for many sessions, reviews, pull requests and bots. It brings its own engine and does not need the CLI.

Both keep accounts, settings and sessions in `~/.agents`, so a session of one opens in the other. Success on the site is an install of either.

## Positioning

- When an account hits its limit, the session moves to the next account and goes on.
- In the measured tasks it spent the least of four harnesses: agent, Claude Code, jcode and pi.

## Operating Context

The CLI installs with one command and updates itself. The app is a package per system. Sessions can run on another computer of the same person over Tailscale. Everything is GPL-3.0.

## Capabilities and Constraints

- CLI: macOS and Linux on arm64 and x86_64, Windows on x86_64.
- App: `Agent.dmg` (macOS 13 or later, arm64), `Agent.exe` (Windows x86_64), `Agent.deb`, `Agent.rpm` and `Agent.AppImage` (Linux x86_64). The `ADE-*` archives beside them are what an installed app updates from.
- On 2026-12-30 no stable release carries the new app. The owner decided that the site offers both products and goes live with the release that has the app.
- The site is static files behind nginx in `site/`, which also serves the installers and caches the releases. No build step.
- Terms are in `GLOSSARY.md`.

## Brand Commitments

- The name is `agent` in lower case for the CLI and `Agent` for the app.
- The mark is an arrow that flies to the right: a head with two eyes and three bars that fade behind it (`ade/Icon`, `site/icon-*.png`).
- 12 figures from the app, each a soft body with the same two eyes, in 12 tones (`ade/web/src/bots-figures.ts`, `ade/web/src/app-icons.ts`).
- The owner rejects for the site: a childish look, motion that runs on its own, too much content, and one more dark developer tool page.

## Evidence on Hand

- Benchmark against Claude Code, jcode and pi: the table and the method in `README.md`.
- The app has no numbers to quote now: those in `docs/adr/0011-ade-is-a-native-gpui-app-again.md` are of the gpui build, and the build of `docs/adr/0013-the-interface-is-react-in-the-system-web-view-on-tauri-3.md` is not measured yet.
- There are no testimonials, customers or user counts. Do not invent any.

## Product Principles

- Say what it does with a number or a command, not with an adjective.
- The install command is always one step away.
- The product is small, and so is its page: no build step, no framework, no third-party request.
- Show the product as it is, in its own words and controls.
