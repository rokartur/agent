<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/icon-dark.png">
  <img src="site/icon-light.png" width="64" height="64" alt="agent">
</picture>

A coding agent in one Rust binary. It signs in with the subscription you already pay for, moves to your next account when one hits its limit, and can rewind any change, files included.

<p>
<a href="https://github.com/rokartur/agent/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/rokartur/agent.svg?style=for-the-badge&labelColor=000000&color=0a0a0a" height="28"></a>
<a href="https://github.com/rokartur/agent/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/rokartur/agent/total.svg?style=for-the-badge&labelColor=000000&color=0a0a0a" height="28"></a>
<a href="LICENSE"><img alt="License" src="https://img.shields.io/github/license/rokartur/agent.svg?style=for-the-badge&labelColor=000000&color=0a0a0a" height="28"></a>
<a href="https://github.com/rokartur/agent/actions/workflows/cli.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/rokartur/agent/cli.yml.svg?style=for-the-badge&labelColor=000000&label=cli" height="28"></a>
</p>

## Install

```sh
curl -fsSL https://agent.rokartur.com/install.sh | sh
```

On Windows:

```powershell
irm https://agent.rokartur.com/install.ps1 | iex
```

macOS, Linux and Windows ([notes](docs/features.md#windows)). It updates itself (`agent update` to update now, [or to pick a version](docs/features.md#choose-a-version)).

The installers check for Bun, ripgrep (`rg`) and `fd`, and on macOS and Linux for Git, Bash and grep too. Git for Windows is optional. They also try to install missing tools for PDFs, images and video, and on macOS and Linux for remote sessions. This can download large packages and request administrator privileges. [See the tool list and installation options](docs/features.md#installation-options).

## Quick start

```sh
agent                              # terminal UI; /login to pick Claude, ChatGPT, GitHub Copilot or Grok
agent -p "Why is this test flaky?" # one-shot; answer on stdout
agent --headless "Fix the lint"    # JSONL events, for scripts and CI
agent -c                           # continue the latest session in this directory
agent --on auto                    # run on the least loaded of your computers, over Tailscale
agent attach                       # return to a running session from any terminal
agent acp                          # Agent Client Protocol for Zed and other editors
```

Open [`/settings`](cli/docs/configuration.md#settings-panel) to search settings, check usage or switch profiles. Use ← and → on the tab strip to switch tabs, ↓ to enter the list, and ← and → on a row to change its value. Use [`/effort`](cli/docs/configuration.md#reasoning-effort) to adjust reasoning or toggle Ultracode for the session.

Memory is on by default. The agent can read and update persistent notes across sessions. The agent automatically loads the available `MEMORY.md` indexes from the selected sources before answering, up to 200 lines or 25,000 characters of each, as Claude Code does. A warning at start and `/status` name an index that is over the limit. It stores user preferences in `~/.agents/memory/`, project notes in `.agents/memory/` at the repository root, and can share notes with [Claude Code’s default project memory](https://code.claude.com/docs/en/memory#storage-location). Choose `.agents`, `.claude`, or `both` under **Skills, instructions & memory source** in `/settings`. Open `/memory` to toggle auto-memory, edit instructions, or browse saved notes.

With a ChatGPT login, `/model` lists the models available to your account, including GPT-6.3 Astra and GPT-6.2 Sol/Astra.

Prefer pay as you go? Save an API key in `/login`: Anthropic, OpenAI, OpenRouter or any provider Agent knows by name. OpenRouter models appear in `/model` with a saved OpenRouter key or `OPENROUTER_API_KEY`. With Google's Antigravity CLI (`agy`) installed and signed in, its models are in `/model` as `antigravity/...` and run on your Google AI plan the way Google allows. The same goes for Meta's Muse Code CLI (`muse`), as `muse-code/...` on a Muse Code subscription; a Model API key in `MODEL_API_KEY` with `{"name": "meta"}` in `custom_providers` runs the same models pay as you go.

Several Claude subscriptions? Connect them to a [usagefleet](https://usagefleet.com) server, hosted or your own. With the usagefleet plugin (`agent plugin install usagefleet`), add its pool in `/login` as "UsageFleet (Proxy)" with the server URL and a device token: `/account` shows one account whose limits are all of them stacked. Large pool requests upload in small chunks. Sessions on the same machine take turns uploading to the same pool so long conversations can run over a VPN.

## Features

- **Desktop app.** Give a [bot](docs/bots.md) a job from the sidebar and follow its progress in the thread. In **Settings → Appearance**, pick an accent color and a background for new threads, or choose **None**. **Reduce motion** follows your system by default. Turn it on to skip animations.
- **All your accounts.** Several Claude and ChatGPT accounts, Anthropic and OpenRouter keys; when one hits its limit, the next takes over.
- **Any model.** Any OpenAI- or Anthropic-compatible server, Ollama and LM Studio included.
- **Rewind.** Esc twice goes back to an earlier prompt, and your files go back with it.
- **Edits that cannot go stale.** Edits by line anchors are refused when the file changed since the last read.
- **Checks its own work.** After each edit, the language server and `.agents/edit-hooks.json` report errors for it to fix.
- **Approvals your way.** Ask before every change, let a reviewer model approve, or `--yolo`.
- **Subagents and sessions.** Parallel child agents, and whole sessions in their own git worktrees, here or on your other computers.
- **Sessions outlive the terminal.** Close it mid-turn and the turn finishes; `agent attach` picks it up again.
- **Extensible.** Plugins in any language, MCP servers, skills, prompts and saved workflows, all in `~/.agents`. Pick MCP servers from Claude Code and Codex with [`/mcp import global` or `/mcp import project`](cli/docs/configuration.md#import-mcp-servers).
- **Claude Code files.** Agent reads `~/.claude/CLAUDE.md`, `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md` and `.claude/rules/` alongside `AGENTS.md`, in [Claude Code's order](docs/instructions-and-tools.md#load-order). In these instructions, `@path/to/file` inserts the file’s text relative to the importing file. Paths can be absolute or start with `~/`, and a space in one needs a backslash before it. When project instructions, including those in parent directories, import files outside the project, Agent asks once at start. Global instructions import any file without asking. Imports skip Markdown code and follow up to four levels and 1 MiB per instruction file. It loads skills from `.claude/skills` and Markdown prompts from `.claude/commands` in your home directory and trusted projects. At the same directory level, `.agents` wins name conflicts. Hooks in `~/.claude/settings.json`, and in a trusted project’s `.claude/settings.json`, run too. A hook’s `timeout` (60 seconds by default) also limits how long Agent waits for output from background jobs the hook starts. Other Claude settings stay separate.
- **Sees more than code.** Web search and fetch, PDFs, videos, generated images, and pages it opens in your browser.

[Every feature in detail](docs/features.md).

## Commands worth knowing

```
/goal           keep going until it is done
/btw            ask aside, keep the session clean
/env            switch this terminal to a session on another computer
/worktree       move the session to a git worktree, or remove one
/changes        every file it touched, with diffs
/skill:<name>   run a skill
/prompt:<name>  run a saved prompt
/profile:<name> turn a skill profile on or off
/voice          talk instead of type (whisper.cpp); /voice settings picks and downloads its model
/fast           standard, fast, ultrafast: quicker output, higher price
/cd <path>      move the session to another directory, keeping the conversation
```

Claude Code and Codex names work too: `/new`, `/rename`, `/branch`, `/approvals`, `/cost`, `/diff`, `/ps` and `/add-dir` are aliases, and `/status`, `/stats`, `/pwd`, `/copy N` and `/release-notes` exist. `/fork` does not: Claude Code's `/fork` leaves the copy running in the background, while `/branch` (agent's `/clone`) switches to it.

## Documentation

- [Features](docs/features.md): every feature, scripts and CI, editors, other providers, Windows
- [Bots](docs/bots.md): bots, captains and routines in the Agent window, and the import from Grok Bot ([comparison](docs/bots-grok-comparison.md))
- [Remote sessions](docs/remote-sessions.md) · [Plugins](plugins/README.md) · [Glossary](GLOSSARY.md) · [Decisions](docs/adr/)

## Compared with Claude Code, jcode and pi

| | agent | Claude Code | jcode | pi |
|---|---|---|---|---|
| Version | 0.1.36 | 2.1.309 | 0.99.1 | 1.4.0 |
| C: finished in time, cases passed per run | **3 of 3**, 388 · 387 · 388 | 2 of 3, 388 · 388 · 388 | 0 of 3, 21 · 21 · 21 | 0 of 3, 387 · 388 · 387 |
| C: time, cost | **1208 s, $4.08** | 1955 s, $7.39 | 2400 s, $4.92 | 2400 s, $5.12 |
| D: time, tool calls, tokens, cost | **69.6 s**, 9.7, **260k, $0.35** | 94.9 s, 13.3, 645k, $0.58 | 197.3 s, 17.7, 954k, $0.89 | 70.7 s, **9.3**, 289k, $0.38 |
| E: time | 161.3 s | **128.6 s** | 224.0 s | 229.4 s |
| E: tool calls, tokens, cost | **7.0, 144k, $0.43** | 8.7, 348k, $0.56 | 12.0, 575k, $0.79 | 10.3, 202k, $0.49 |
| Reply to "OK", median of 15 | **1.10 s** | 3.08 s | 5.24 s | 1.44 s |
| Base context | 3.2k | 20.2k | 23.4k | **2.6k** |
| CPU, memory when idle | **0.04 s, 25 MB** | 0.82 s, 299 MB | 0.31 s, 45 MB | 0.49 s, 135 MB |

<details>
<summary>How it was measured</summary>

Same model (Claude Opus 5.5, medium thinking), same prompt, three large tasks, 3 runs each. On every run agent, jcode and pi start together, each with only its login. Claude Code ran the same tasks a day later on its own, on a MacBook with the same chip (M1 Max), also with only its login. C: write a jq interpreter in TypeScript, checked on 388 programs against jq 1.7.1, 40 minute limit. D: fix 11 reported bugs in marked, a 4,000 line Markdown renderer, where 1687 inputs must render byte for byte as the original. E: port Python's difflib to TypeScript, checked on 2916 cases from CPython.

In C, jcode spent all 40 minutes trying jq and wrote no code. pi had a working interpreter in all three runs, but two were still checking it when time ran out, and one waited 16 minutes on a command that never ended; agent stops a command after 2 minutes. Claude Code passed every case in every run; in C one of its runs was still checking its interpreter against jq when time ran out. In D one pi run and one jcode run missed one case. Run to run, times vary more than the gaps between agent and pi in D and E. The reply to "OK" varies from series to series too: in the previous one, on another Mac, agent took 2.78 s and pi 1.67 s.

</details>

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Report vulnerabilities as described in [SECURITY.md](SECURITY.md), not in a public issue.

## License

[GPL-3.0-or-later](LICENSE).
