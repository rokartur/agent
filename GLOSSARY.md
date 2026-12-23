# agent

A coding agent in one Rust binary: a terminal UI that runs model sessions against your own accounts, with tools, plugins, skills and subagents.

## Sessions

**Session**:
One conversation with the model in one project directory, with its full history, saved under `~/.agents/sessions`.
_Avoid_: Thread, chat, conversation

**Turn**:
One message to the model and everything the agent does until it waits for the next one.
_Avoid_: Run, step

**Compaction**:
Replacing the older part of a session's history with a summary, keeping recent messages verbatim.
_Avoid_: Summarization, condensing

**Clearing**:
Replacing the results of the oldest tool calls with a short note, while the calls and the rest of the history stay. The `condense` setting turns it on.
_Avoid_: Compaction, condensing, pruning

**Message thread**:
The copy of a session's history that the Anthropic API keeps between turns, so a turn sends only its new messages. One session can start many, one after each compaction or rewind.
_Avoid_: Thread alone, which reads as a session

**Rewind**:
Going back to an earlier prompt in a session, with the files the agent changed restored to that point.
_Avoid_: Undo, revert

**Goal**:
A condition the session keeps working toward across turns until it is met.
_Avoid_: Task, objective

## Models and accounts

**Provider**:
A service that serves models: Anthropic, OpenAI, GitHub Copilot, xAI, OpenRouter, or a custom provider.
_Avoid_: Vendor, backend

**Custom provider**:
An OpenAI- or Anthropic-compatible server named in `custom_providers`.
_Avoid_: Endpoint, local provider

**Account**:
One set of credentials for a provider: a subscription login or an API key. A provider can have several accounts; the agent moves to the next when one hits its limit.
_Avoid_: Key, login, profile

**Catalog**:
Every model the configured accounts can use, as listed in `/model`.
_Avoid_: Model list, registry

**Image model**:
The model the `ImageGenerate` tool draws with: `gpt-image-2` behind a ChatGPT login. The `image_model` setting overrides it; never in the catalog.
_Avoid_: Image generator, imagegen

## Control

**Permission mode**:
How much the agent does without asking: `ask`, `auto` (edits in the workspace run, a reviewer model approves or denies the rest) or `full access`.
_Avoid_: Approval mode, autonomy level

**Reviewer**:
The model that approves or denies tool calls in `auto` permission mode.
_Avoid_: Judge, approver

**Trusted project**:
A project whose own `.agents` folder loads, and whose edit hooks run, because the user ran `/trust` in it.
_Avoid_: Allowed project, safe project

**Edit hook**:
A check from `.agents/edit-hooks.json` that runs after each file edit and reports problems back to the model.
_Avoid_: Post-edit check, linter hook

## Extensions

**Plugin**:
A folder with `plugin.json` and a program that speaks JSON-RPC over stdin, adding tools, `/` commands and settings.
_Avoid_: Extension, add-on

**Skill**:
A folder with a `SKILL.md` of instructions the model loads when a task matches its description. Its body takes Claude Code's placeholders: `$ARGUMENTS`, `$ARGUMENTS[N]` and `$N` from 0, `$name` for the names in `arguments`, and `${CLAUDE_SKILL_DIR}`; `\$` keeps one literal. Args no placeholder takes follow as `ARGUMENTS: <args>`.
_Avoid_: Prompt, recipe

**Sub-skill**:
A skill folder inside another skill's folder, named `parent:child`. The system prompt names it only on its parent's line; loading the parent lists it with its description.
_Avoid_: Nested skill, child skill

**Profile**:
A named set of skills, by name or `owner/repo` source, in `skill_profiles`; its skills load only while `/profile:<name>` has it on, even ones in `disabled_skills`. Skills no profile holds load unless disabled.
_Avoid_: Mode, skill set

**Subagent**:
A child agent process a session starts for a piece of parallel work; it reports its answer back to the parent.
_Avoid_: Worker, child session

**Managed session**:
A whole interactive session another session started with `StartSession`, here or on another computer. It reports each answer and each wait for the user to its orchestrator, and keeps running, also while idle, until its orchestrator or the user stops it, even when the orchestrator ends.
_Avoid_: Child session, worker, subagent

**Orchestrator**:
The session that started a managed session. A role a session takes by calling `StartSession`, not a mode: it has no setting or flag.
_Avoid_: Orchestrating mode, manager, parent

**Workflow**:
A JavaScript script that orchestrates many subagents in the background and returns one result.
_Avoid_: Pipeline, swarm

**Code mode**:
The setting under which the model may send a JavaScript script that makes its tool calls itself and returns one value, through the `Code` tool.
_Avoid_: REPL, scripting mode

**Peer**:
Another interactive session on this or another of the user's computers, reachable with `SendMessage`; one on another computer is addressed `<environment>:<session>`.
_Avoid_: Sibling, neighbour

**Page**:
An HTML page the model writes with the `Page` tool: a document or a choice between UI mocks, saved in the session's folder (with `--no-session`, in the run's temp folder, removed on exit) and served by its session server to the user's browser, which can answer back.
_Avoid_: Generative UI, artifact, canvas

**UI block**:
A ```ui fenced block of JSON in a reply that the terminal draws in its place: text, stats, progress bars, sparklines, timelines and charts, stacked or side by side.
_Avoid_: Widget, generative UI, card

**Git sidebar**:
The column /git opens right of the session: every repository in the working directory and up to two levels below it, each of their worktrees, and the files each one changed against HEAD, whoever changed them. A file opens its diff beside it.
_Avoid_: Changes panel (that is /changes, this session's own edits), sidebar

## Remote sessions

**Session server**:
The `agent serve` process that runs one interactive session, its TUI included; terminals attach to it as clients.
_Avoid_: Daemon, backend

**Client**:
A terminal or a window attached to a session server. A terminal sends its keys, mouse and size and shows the frames the server draws; a window asks for `events` (ADR 0006) and shows them as a chat.
_Avoid_: Frontend, viewer

**Attach**:
Connecting a client to a running or saved session; several clients can attach to one session at once. Closing the client detaches it and leaves the session running.
_Avoid_: Join, connect, resume

**Host**:
The computer a session runs on: its files, shell, settings and accounts are the ones the session uses.
_Avoid_: Server, remote, target

**Environment**:
A host as the TUI offers it when starting a session: `local`, a computer named in settings, or one of the user's computers found online on the tailnet, by its Tailscale name.
_Avoid_: Machine, remote, target

**Listener**:
`agent serve --tailnet`: the one process on a host that accepts its owner's other computers over Tailscale and hands each connection to a session server there.
_Avoid_: Daemon, gateway, relay
