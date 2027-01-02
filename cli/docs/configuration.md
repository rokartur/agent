# Configuration

Everything lives under `~/.agents` (the agent dir) and, per project, under `.agents` next to the code. Copying `~/.agents` moves the whole setup.

## `~/.agents`

| Path | Owner |
|---|---|
| `settings.json` | `settings.rs`; schema and defaults in `src/settings.schema.json`, embedded in the binary. `jq '.properties \| keys' src/settings.schema.json` lists every key. |
| `accounts.json` | `api/accounts.rs`, see [providers.md](providers.md) |
| `sessions/<id>.jsonl` | `agent/session.rs`, see [sessions.md](sessions.md) |
| `sessions/<id>/` | the session's folder: `pages/` (`tools/page.rs`) and `workflows/` (`agent/workflow.rs`) |
| `snapshots/` | `agent/snapshots.rs`: a private git repo for rewind |
| `skills/<name>/SKILL.md` | `agent/prompt.rs` |
| `prompts/<name>.md` | prompt templates, `/prompt:name args`; `plan.md`, `code-review.md`, `eval-builder.md` and `eval-reviewer.md` override the built-in prompt of that name |
| `SYSTEM.md`, `APPEND_SYSTEM.md` | replace or extend the built-in preamble |
| `swarm-prompt.md` | the subagent prompt, `agent/subagent.rs` |
| `modes/` | cached ponytail and caveman rule files, `agent/modes.rs` |
| `plugins/<name>/` | `plugins.rs` |
| `mcp.json`, `mcp-auth.json` | `mcp/config.rs`, `mcp/oauth.rs` |
| `cache/mcp-tools/` | the last tool list of each command MCP server, `mcp/tool_cache.rs` |
| `web-search.json` | optional SearXNG URL and search provider settings, `tools/web/providers.rs` |
| `workflows/` | saved workflow scripts and run logs, `agent/workflow.rs` |
| `history.jsonl`, `skill-usage.jsonl` | prompt history, `/skill-usage` |
| `peers/<pid>.sock`, `<pid>.json` | cross-session messaging, `agent/peers.rs` |

## A project's `.agents`

Looked up in `cwd` and its parents up to the git root, nearest first. A project is **untrusted** until `/trust` or `--trust` adds its root to `trusted_projects`; until then it contributes only its instruction files (`AGENTS.md`, `CLAUDE.md`) and, with memory mode on, the notes in `.agents/memory/MEMORY.md`. Trusted, it also contributes `SYSTEM.md`, `APPEND_SYSTEM.md`, `skills/`, `prompts/`, `swarm-prompt.md`, `workflows/` and the subagents in `agents/`, and it runs the commands in `edit-hooks.json` and the lifecycle hooks under `hooks` in `settings.json`. Subagents and lifecycle hooks are read at the project root only, and also from `.claude/agents/` and `.claude/settings.json` there. `conflict_priority` decides whether a project or global skill wins a name clash.

A trusted project also layers `settings.json` and `settings.local.json` (yours, keep it out of git) from each of those `.agents` dirs over the global file: git root first, cwd last, `settings.local.json` over `settings.json`, each key replacing the earlier value (`settings::load_in`). A project file may set only `model`, `default_model`, `thinking`, `default_thinking`, `small_model`, `output_style`, `caveman`, `ponytail`, `auto_compact`, `reserve_tokens`, `keep_recent_tokens`, `condense`, `context_windows`, `expand_tools`, `expand_thinking`, `subagents` and `rtk` (`PROJECT_KEYS`). Its `permissions.ask` and `permissions.deny` are added to the global lists; `permissions.allow` and every other key are ignored and named in a notice at start, except `hooks`, which run as said above. So a project's settings can tighten approval but never loosen it or grant the project trust. `/settings` writes the global file, so a key the project sets stays overridden. Layers apply to sessions started after `/trust`.

`.mcp.json` in the project is read in every project but each server runs only once approved in `/mcp` (`approved_mcp`).

### When an MCP server starts

A server with a `command` starts at the first call of one of its tools and then runs until the session ends. Its tools are offered before that from a list kept under `~/.agents/cache/mcp-tools`, per command, arguments, `env` and working directory. A session without a list younger than 4 hours starts the server once to read its tools and stops it again. Pressing `r` in `/mcp` does the same. When the server does not start, the call returns the error with the server's name, and the kept list is dropped.

Set `"eager": true` in its entry to start it with every session instead, for a server that watches files or opens a port:

```json
{ "mcpServers": { "watcher": { "command": "npx", "args": ["my-watcher"], "eager": true } } }
```

A server with a `url` connects with the session, and so do the servers an editor passes over ACP.

### Import MCP servers

- `/mcp import global` copies user servers from `~/.claude.json` and `$CODEX_HOME/config.toml` (default `~/.codex/config.toml`) into `~/.agents/mcp.json`. Enabled servers can be used immediately.
- `/mcp import project` copies the current directory’s local servers from `~/.claude.json` and `.codex/config.toml` into `.agents/mcp.json`. Agent already reads `.mcp.json` directly. Open `/mcp` and press space to approve each project server.

Both commands open a list with nothing selected. Move with ↑/↓, press space to toggle a server or `a` to select or clear all available servers. Enter imports the selection. Esc cancels without writing. In a session window, select the server names and choose **Import selected**.

Existing entries in the selected scope win. For new names, Claude Code takes precedence over Codex. Import supports stdio and streamable HTTP. Environment references stay as references. Literal credentials are copied with the configuration, so check the project file before committing it. OAuth sessions stay with the original client. Press `l` in `/mcp` to sign in again.

## Source for skills, instructions and memory

In `/settings` → Config, **Skills, instructions & memory source** (`context_source`) selects the layout the agent uses when loading and maintaining these files.

| Source | Skills | Instructions | Memory with memory mode on |
|---|---|---|---|
| `.agents` | Global and trusted project `.agents/skills/` | Global `~/.agents/AGENTS.md` and project `AGENTS.md`, including nested files | Global and project `.agents/memory/` |
| `.claude` | Global and trusted project `.claude/skills/` | Global `~/.claude/CLAUDE.md` and `~/.claude/rules/`, project `CLAUDE.md`, `.claude/CLAUDE.md`, `.claude/rules/` and `CLAUDE.local.md`, or `AGENTS.md` when the project has no CLAUDE.md | Claude Code's project memory |
| `both` (default) | Both layouts | Both layouts | All three memory directories |

The selection applies to subsequent requests and persists across sessions. A memory edit gets automatic permission only inside a selected memory directory. Standard file tools keep their usual permission rules for explicit edits.

## Memory mode

Auto-memory is on by default. Open `/memory` to toggle it, edit user or project instructions, or browse the selected memory folders. Press Enter to open a row, Ctrl+S to save a file, and Esc to go back. You can also use `/memory on`, `/memory off`, or **Memory mode** in `/settings`. Turning it off keeps saved notes.

Before each model request, the agent loads the first 200 lines or 25 KiB of each selected `MEMORY.md` index, whichever limit comes first. This includes the first request in a new or resumed session. The agent opens linked topic files as needed and updates notes in the selected directories.

- `~/.agents/memory/` for preferences shared across projects.
- `<project-root>/.agents/memory/` for project notes, also in a project you have not trusted. Outside a Git repository, the working directory is the project root.
- `~/.claude/projects/<project>/memory/` for the project's default Claude Code auto memory. Linked worktrees share the main checkout's Claude memory.

Explicit permission rules, before-tool hooks and plan mode still apply.

## Shell environment

On Unix, Bash and `!` commands use the exported environment from a login shell at startup. Bash and zsh also load interactive aliases and functions. Zsh functions run in a separate zsh process, so changes they make to the working directory or environment stay in that process. Fish supplies exported variables only. Use `/reload` to refresh the snapshot. The login shell runs beside the session, and the first command waits for it. If login fails or takes over five seconds, agent warns and keeps its inherited environment.

Set `"shell_snapshot": false` in `~/.agents/settings.json` to skip login shell startup.

## Settings panel

Open `/settings` or `/config` to see the current values in Config. Focus starts on the tab strip, where Left and Right switch between Status, Config, Usage, Stats and Profiles. Down, Enter or Space moves focus into the list. There, move with Up and Down, Page Up and Page Down, Home or End; Up on the first row goes back to the tab strip. Left and Right change the selected row's value backward and forward, Space and Enter step it forward, and on a row with its own picker, such as Model, Right and Enter open the picker. Tab and Shift+Tab switch tabs from anywhere. Each change is saved and applied at once; Esc closes without undoing it. The bottom line lists the keys for the current focus.

`/config <row>=<value>` sets one row without opening the panel, for example `/config theme=light` or `/config auto-compact=off`. The row is its name in Config, case, spaces and punctuation ignored, so `auto_compact` also works. The value is one of the values the row shows; switches also take `true` and `false`. An unknown row or value changes nothing and lists the valid values. `/config <row>` opens Config on that row. Rows with their own picker, such as Fallback model or Context window, open only that way; `/config model=<name>` and `/config thinking=<level>` work like `/model` and `/effort`.

**Auto-update** (`auto_update`), on by default, checks for a newer release at every start and installs it in the background; a green line then asks you to restart agent. Off, only `agent update` and `/reload` install one. **Update channel** (`update_channel`) picks which releases count.

**Unload idle sessions after** (`unload_idle_sessions_after_minutes`) ends a session that has no terminal attached and nothing running, 30 minutes after it went idle by default. It stays saved, and `agent attach <id>` or `/resume` opens it again. `off` keeps every session loaded until you quit it, which costs its memory. Another number of minutes can go in `settings.json`; the row then lists it too. The change applies to this session and to ones that start later. A session an agent started with `StartSession` never unloads for being idle: it stays until that agent or you stop it.

`/fast` steps through standard, fast and ultrafast. `/fast on` sets fast, `/fast off` sets standard, and `/fast ultrafast` sets ultrafast. Repeating the same argument keeps the same speed.

Press `/` or start typing to search, from the list or the tab strip. Enter changes the highlighted result, and Left and Right move the cursor in the search text. Esc clears the search and keeps the found row selected. Press Esc again to close settings. In Profiles, Space enables or disables the selected profile.

Usage shows subscription limits when available and each model’s share of local tokens. Press `d` for 24 hours or `w` for seven days. Stats counts sessions with recorded usage. The session span measures time between the first and last recorded requests in the selected period, including idle time.

In Stats press Down, then Left or Right to switch between Overview and Models. Press `r` to cycle all time, seven days and 30 days. The calendar shows the past year. The daily chart covers up to 366 days and the six busiest models. Page Up and Page Down scroll long panels. Ctrl+S copies the report.


## Theme

Open `/theme` to pick the TUI's colors. `auto` asks each attached terminal for its background when it attaches and again when it regains focus, falling back to `COLORFGBG`, then dark. `light` and `dark` force one, `dark-daltonized` and `light-daltonized` show added and removed lines, ok and error as blue and orange instead of green and red, and `ansi` uses only the 16 colors of the Linux console and conhost. A set `NO_COLOR` turns colors off. Syntax theme picks the colors of code blocks and diffs: `auto` adapts OneHalfDark to the theme, a named one shows as its author made it.

While a dialog such as `/model`, `/config` or a permission prompt is open, everything above it is dimmed. A permission prompt or question taller than the screen scrolls with PgUp, PgDn, the mouse wheel and its scrollbar. Drag the scrollbar with the mouse, or click it to jump there; the transcript's works the same way. It is thicker while the mouse is over it or holds it. Turn off Dim behind dialogs in `/config` (`dim_behind_dialogs` in `settings.json`) to keep it at full brightness, or start `agent` with `AGENT_DIM_BEHIND_DIALOGS=0` to do so in one terminal. With `NO_COLOR` set, the terminal's faint text attribute does the dimming.

## Reduced motion

With **Reduce motion** in `/config` (`reduce_motion`) at `on`, the working glyph, its label, the running tool's dot, the done row's flash and the effort slider hold still and the token count jumps to its value. Elapsed time, counts and tool output keep updating, and a working session redraws when a second passes instead of every 80 ms. `off` always animates.

`auto`, the default, asks the computer of each terminal once as it attaches: `REDUCE_MOTION=1` or `PREFERS_REDUCED_MOTION=1` if set, then the system setting. That is Reduce motion on macOS, Animation effects on Windows, and on Linux GNOME's `enable-animations`, `gtk-enable-animations` in the GTK `settings.ini` or KDE's animation speed, all read from their files. Over ssh only the variables count, since the system setting there is not that of the computer in front of you. After changing the system setting, attach again.

`AGENT_REDUCE_MOTION=1` or `0` overrides both the setting and the system for the terminal it is set in. All terminals attached to a session draw the same frame, so it holds still while any one of them needs that.

## Hidden characters

Characters that draw nothing can hide instructions in a web page or a tool result, or make code read differently from what it does. The terminal shows each one as its code in the warning color: `U+200B` (zero-width space), `U+202E` (text direction override), `U+FEFF` (byte order mark), `U+E0041` (Unicode tag). A code can be selected like other text, and copying from the screen copies it. The model, the tools and a sent prompt keep the original characters, and so does `/copy`.

A character that a visible one needs stays as it is: joiners and variation selectors in emoji, joiners in Arabic, Persian and Indic words, variants of Chinese and Japanese characters, the flags of England, Scotland and Wales. Direction marks (`U+200E`, `U+200F`) always show, also in Arabic and Hebrew text. A bare URL ends before a hidden character; a Markdown link keeps its target.

Turn it off with **Show hidden characters** in `/config` (`show_hidden_characters`), or start with `AGENT_SHOW_HIDDEN_CHARACTERS=0` in the environment. The variable counts in every session its terminal is attached to, and other terminals on the same session then see no codes either.

## Reasoning effort

Open `/effort` or `/thinking` to see the current level and the model's default when available. Move with the arrow keys or `h j k l`, or press a row number. Enter makes the level your default in `~/.agents/settings.json`. Press `s` to use it only until `/clear` or exit. Esc and Ctrl+C cancel. Press Tab in the slider to toggle Ultracode, then confirm with Enter or `s`. This asks the agent to run a dynamic workflow for each new ordinary prompt until you turn it off, clear the session or exit. Workflows can launch multiple subagents and use more tokens.

In `/model`, use Left and Right to adjust the highlighted model's effort before pressing Enter.

`/effort high` sets a level directly. Tab completion lists the model's supported levels. When the model supplies no list, the choices are `off`, `minimal`, `low`, `medium`, `high`, `xhigh` and `max`. Switching models uses the closest supported level at or below your choice, or the lowest available level. Alt+T (Option+T on macOS) cycles through the available levels. Shift+Up and Shift+Down step one level up or down; in a draft of several rows they move the cursor. Terminal.app sends them as plain arrows, so Ctrl+X then `=` or `-` does the same there. `chat:effortUp` and `chat:effortDown` in `~/.agents/keybindings.json` rebind them, and `null` turns one off.

Shift+Tab cycles the permission mode: ask, accept edits, plan, auto, and back to ask. Full access joins the cycle only when the session started in it (`--yolo`). The modes row under the editor shows any mode other than ask. The change lasts for this session; `/permissions <mode>` saves one. A change during a turn applies from the next tool call. Where a terminal does not report Shift+Tab, Alt+M does the same. Alt+P opens the model picker and Alt+O steps the speed like `/fast`. On macOS with Option not sent as Meta, Option+T and Option+P type `†` and `π` on a US layout, and agent reads those characters as the shortcuts. Option+O and Option+M type letters other languages use (`ø`, `µ`), so they need Option as Meta.

`/effort status` shows the effective level and its source. `/effort auto` uses the model's default for this session, falling back to the saved or launch level. Neither command changes the file. With `default_thinking` configured, Enter and `/effort high` update it, while Alt+T, `/model` and `/settings` changes last only until `/clear`. Changes during a turn take effect on the next turn.

Launch with `agent --effort low` or `agent --thinking low` to override the initial level for this run.

## Move between conversations

Alt+Shift+Left or Alt+H goes back through the conversations and subagents this session has shown, and Alt+Shift+Right or Alt+L goes forward, up to 100 places. Opening another conversation after going back drops what was ahead. The draft stays in the prompt. Panels are not places, and `/attach` moves the terminal to another session, which has its own history. Rebind the keys with `nav:back` and `nav:forward` in `~/.agents/keybindings.json`: Windows Terminal profiles can keep Alt+Shift+arrows for resizing panes, and on macOS Option+H and Option+L type letters unless the terminal sends Option as Meta.

## Paths that ask before a sandboxed command opens them

```json
{ "sandbox": { "mode": "workspace-write", "filesystem": { "ask": ["~/.ssh", "~/.aws", "secrets"] } } }
```

With `/sandbox` on, a command that names one of these files or folders runs only after you allow it, for that command or for the session, in every permission mode. A command that reaches one without naming it finds it closed, and the agent is told how to ask. A path without `~` or `/` in front is in the working directory. The list covers shell commands only: for `Read` and the edit tools use `permissions` rules. Windows has no sandbox yet, so the list does nothing there.

## System prompt

`agent/prompt::system` assembles, in order: the preamble (`SYSTEM.md` or the built-in), `APPEND_SYSTEM.md`, the project context (`AGENTS.override.md`, `AGENTS.md` or `AGENTS.MD` in cwd, wrapped in `<project_instructions path=...>`), the skills list, then the output style (`output_style`: Claude Code's built-in `outputStyle` prompts in `agent/output-styles/`), ponytail and caveman section. The cwd section goes after the cached system block so a `/worktree` move keeps the prompt cache.

An `AGENTS.md` below cwd is attached to the first `Read` result that reaches its directory, once per session (`nested_instructions`): the file closest to the code applies.

Skills are the `SKILL.md` frontmatter (`name`, `description`, `disable-model-invocation`, `arguments`, `argument-hint`) listed in the prompt; `/skill:name args` or the `Skill` tool expands the body in a `<skill>` block (substituting `${CLAUDE_SKILL_DIR}`). In the TUI, `/name args` runs the skill unless a command has that name, and `/name` typed after prompt text offers skills: Tab moves the pick to the front. Templates use pi's placeholders: `$1`, `$@`, `$ARGUMENTS`, `${1:-default}`, `${@:2}`.

## Migration boundaries (Claude Code → `agent`)

- **Instructions & precedence:** Files load in [Claude Code's order](../../docs/instructions-and-tools.md#load-order): global ones before ancestor-to-`cwd` project files, and in each directory the Claude files before `AGENTS.override.md` > `AGENTS.md` > `AGENTS.MD`. A file reached twice, through a symlink or an import, loads once. `@path` imports expand relative to the importing file; `@~/path`, absolute paths and `\ ` for a space work as in Claude Code. Global files import any file. For the others, a file outside the project root (the git root, or `cwd` outside a repo) loads only once approved: the TUI asks at start and saves the answer per project in `external_imports`. Until then, and in non-interactive runs without a saved approval, the import is left out; **/memory → Instruction sources** can still allow a single one until exit. An approval covers later imports of that project too, but not those of `/workspace` extra dirs. Nested files below `cwd` or inside `/workspace` extra dirs attach on the first `Read` into that subtree.
- **Trust boundary:** Untrusted projects contribute only `AGENTS.md` / `CLAUDE.md` instructions and, with memory mode on and `context_source` other than `.claude`, the notes in `<project-root>/.agents/memory/MEMORY.md`. The model reads both, so turn memory mode off to keep a cloned repository's notes from it. An MCP server in `.mcp.json` runs only once approved in `/mcp`. `SYSTEM.md`, `APPEND_SYSTEM.md`, project `skills/`, `prompts/`, `swarm-prompt.md`, `edit-hooks.json`, `workflows/`, `.agents/agents/`, `.claude/agents/`, `.claude/skills/`, `.claude/commands/`, the `hooks` in `.agents/settings.json` and `.claude/settings.json` and layered `settings.json` / `settings.local.json` require `/trust` or `--trust`.
- **Skill conflict resolution:** `conflict_priority` (`project` vs `global`) chooses which skill wins when global and trusted project directories define the same skill name; the losing skill is recorded as shadowed. Changes to `context_source` or `conflict_priority` take effect on the next request/reload.
- **Memory boundaries & limits:** When memory mode is on, each selected `MEMORY.md` (`~/.agents/memory/`, `<project-root>/.agents/memory/`, `~/.claude/projects/<project>/memory/`) is capped at the first **200 lines or 25 KiB**, whichever comes first, before every request.
- **Settings & extensions requiring translation:**
  - `SKILL.md` frontmatter keys beyond `name`, `description`, `disable-model-invocation`, `arguments`, and `argument-hint` (such as Claude Code `allowed-tools` or `context: fork`) are ignored unless translated to `agent` tool/permission rules.
  - The managed `CLAUDE.md` loads, but Claude Code managed enterprise policies (`/Library/Application Support/ClaudeCode/managed-settings.json`, etc.) and plugin marketplace manifests have no automatic importer; translate allow/ask/deny rules into `~/.agents/settings.json` (`permissions`) and hooks into `before_tool` / lifecycle hooks (`/hooks`).

## `.agents/edit-hooks.json`

```json
{"onStop": {"*.ts": ["fmt {files}", "check {file}", "tsc"], "*.md": "fmt {files}", "src/**": "never"}}
```

Each edited file goes to the first glob it matches; a glob with a slash matches the path from the config dir. Commands run in the directory holding `.agents`, with `{file}` or `{files}` substituted, when the turn ends. The nearest config above each file wins; the walk stops at the repository root. A broken config errors for its directory only. The TUI shows one row per run with how many commands ran and failed; Ctrl+O lists each command and the output of the failed ones.

## Settings that are not in `/settings`

`/settings` covers the common keys. The rest, such as `glyphs`, `inline_diffs`, `prompt_suggestions`, `context_windows`, `custom_providers`, `accounts.*`, `condense.*`, `lsp`, `plugin_settings`, `headroom_env`, `on_start`, `permissions`, `before_tool`, are edited in `settings.json`; the schema's `description` is the documentation. `save_change` writes the file 0600 and keeps keys it does not know.
