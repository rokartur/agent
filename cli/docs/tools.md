# Tools

Built-in tools are defined in `tools/mod.rs` (`FACTS` holds per-tool facts, `schemas` loads `tools/tools.json`, `run` dispatches by name). MCP tools arrive as `mcp__<server>__<tool>`, plugin tools as `<plugin>__<tool>`.

| Group | Tools | Code |
|---|---|---|
| Files | `Read`, `Write`, `Edit`, `ReplaceLines`, `InsertLines`, `NotebookEdit`, `Grep`, `Glob`, `LSP` | `tools/mod.rs`, `tools/notebook.rs`, `agent/lsp.rs`, anchors in `tools/hashline.rs` |
| Shell | `Bash`, `TaskOutput`, `TaskStop` | `tools/bg.rs`, `tools/rtk.rs`, `tools/guard.rs` |
| Agents | `Agent`, `WaitForAgents`, `SendMessage`, `ListAgents`, `StartSession`, `delegate_task`, `Workflow` | `agent/subagent.rs`, `agent/workflow.rs`, `agent/peers.rs`, `serve.rs` |
| Planning | `Todo`, `Goal`, `EnterPlanMode`, `ExitPlanMode`, `Skill` | `tools/todo.rs`, `tools/goal.rs`, `tools/plan.rs` |
| User | `AskUserQuestion`, `PushNotification`, `Page` | `tools/ask.rs`, `tui/notify.rs`, `tools/page.rs` |
| Devices | `WidgetSet`, `WidgetList`, `WidgetDelete` | `tools/widgets.rs` |
| Time | `ScheduleWakeup`, `CronCreate`, `CronDelete`, `CronList` | `tools/cron.rs` |
| Web | `WebSearch`, `WebFetch`, `GetSearchContent` | `tools/web/` |
| Media | `Video`, `ImageGenerate` | `tools/video.rs`, `tools/image.rs` |
| Git | `EnterWorktree`, `ExitWorktree` | `worktree.rs` |
| Scripts | `Code` | `agent/code.rs` |

See `FACTS` in `tools/mod.rs` and `tools/tools.json` for the live inventory and schemas. `--tools a,b` (print, json, headless, acp) and `--parent` (subagents) narrow the list; `Agent.only_tools` is the filter.

## WebSearch and WebFetch

`WebFetch` accepts a URL directly without a prior search. Its permission and destination checks still apply.

`WebSearch` runs in the background so the model can continue with other work. Up to four calls can run at once. Results arrive after a tool batch or when the model ends its step. The session waits for outstanding searches before finishing. A `Code` script receives the result directly when it awaits the tool.

Each `WebSearch` call can run up to eight backend searches. The model can call it again in the same answer. An interactive session starts with 200 calls and regains 100 per hour, up to its cap. Open `/usage` to see the remaining calls. Local workflow and Code workers share the parent counter. `WebFetch` and `GetSearchContent` cost no search calls.

Set `CLAUDE_CODE_MAX_WEB_SEARCHES_PER_SESSION` and `CLAUDE_CODE_WEB_SEARCH_REFILLS_PER_HOUR` to positive integers before launching Agent. Invalid values and zero select the defaults. At the limit Agent skips the search and asks the model to disclose the limit and continue with available results. A fresh conversation or `/clear` starts with a full allowance unless a workflow or worker is still running. In print, JSON, headless and ACP modes the allowance starts over for each user prompt, including after resume.

Simple queries use a separate model request on supported Anthropic and Codex routes. This can add token and search charges. Provider restrictions still apply. Local search options such as `domainFilter`, `includeContent` and explicit providers use the local search chain. `category` works with SearXNG only; an answer from DuckDuckGo says it was not applied. A call no provider answers returns an error with each provider's reason. The counter stores a timestamp and refill balance under `~/.agents/search-usage/`. It contains no query text.

Set `native_web_search` to `false` to keep every search on the local chain. `web_search_max_uses` lowers or raises the eight paid Anthropic searches one call may make.

`delegate_task` starts an interactive child with a `title` and a self-contained `task`. It inherits the current permission mode at launch. Optional `model`, `effort`, `worktree`, `cwd` and `on` select the model, reasoning effort, Git checkout, directory and linked computer. Hosts that cannot honor ask or accept-edits must reject the launch. The child reports back and cannot start another session. Use `agent attach` to answer a pending approval. A delegated session unloads once idle like one you opened; one from `StartSession` stays until it is stopped.

## Line anchors

`Read` and `Grep` serve each line with a 4-letter anchor (`ABCD│text`). `ReplaceLines` and `InsertLines` address lines by anchor. `Edit` replaces exact `old_string` with `new_string` (or applies an `edits` array all-or-none), either by `file_path` without a prior read or scoped between `replace_from` and `replace_to` anchors. The anchor registry (`tools/hashline.rs`) is session-wide: an anchor names one line of one file at one version, and an edit that replaces lines retires their anchors. An edit naming a retired or unknown anchor is refused, which is how a file changed since the last read cannot be overwritten silently.

Every anchor is four ASCII letters so a long session can hold one per line read without growing the context much.

## PDF

`Read` on a file that starts with `%PDF-` returns its text through poppler's `pdftotext -layout` (`tools/pdf.rs`), with no anchors: 20 pages per call, `pages` (`"3"`, `"21-40"`) picks others, 50KB at most. A scan has no text, so the result names the `pdftoppm` command that renders its pages to PNG files, which `Read` shows as images.

## Bash

`Bash` runs `sh -c` with the command first passed through `rtk rewrite` when `rtk` is on and installed (`tools/rtk.rs`): rtk exits 0 or 3 with a replacement, 1 when it has none, 2 when it refuses. Output loses ANSI sequences and keeps its last `max_bytes`; the full log lands in a temp file named at the end.

`tools/guard.rs` refuses destructive or wasteful command shapes before they run (in every permission mode): catastrophic deletion of `/`, home, or top-level system folders (bypassable only via `AGENT_ALLOW_DANGEROUS_RM`), recursive PowerShell `Remove-Item`, a blind `sleep` (>= 15 s outside a loop), `gh pr merge` chained after `gh pr checks` with `;` or a pipe (drops the exit status), and one-file in-place `sed -i` / `perl -i` edits outside scratch dirs. A direct Bash call that is only plain file reads (`cat`, `head`, `sed -n`) runs as `Read` in the same turn so the lines come back with anchors.

`run_in_background: true` starts the command in its own process group tracked by `tools/bg.rs`; its exit arrives as a follow-up message, `TaskOutput` peeks, or with `block` waits for the exit up to `timeout` ms, `TaskStop` sends SIGTERM then SIGKILL; on Windows it ends the process tree with taskkill at once. For a subagent, a workflow and a started session too, `TaskStop` waits up to 5 s for the exit and returns the final state; Esc ends the wait, not the stop.

## Code mode

Experimental, off by default: `code_mode` in `settings.json` ("Code mode" in `/settings`) offers the `Code` tool. On Anthropic its definition stays loaded where other rare tools wait behind tool search (`CORE_TOOLS` in `api/request.rs`): a model that sees only the name never writes a script. A project's settings file cannot turn it on. The model sends a JavaScript script, the body of an async function, and `agent/code.rs` runs it in an embedded QuickJS sandbox with two globals (`agent/code-harness.js`): `tool(name, input)` and `` $`cmd` ``, which is `tool("Bash", ...)` with interpolated values shell-quoted; a value that is `undefined`, `null`, an object, a function or a promise the script did not await throws a `TypeError` and no command runs. The tool result is the lines the script printed with `console.log`, then its `return` value; nothing the calls print reaches the model unless the script passes it on.

Each `tool()` call goes through `Agent::run_call`, the function a call from the model's reply goes through, so it gets the same permission check, `before_tool` hooks, plan-mode block, rewind checkpoint, LSP report and edit hooks, and shows in the transcript as its own row under the `Code` row (id `<code call id>-<n>`). A script reaches only the tools offered to the model, so `--tools` and a subagent's shorter list hold inside it, and it cannot call `Code`. Calls run one at a time on the agent's thread, in the order made, with one exception: foreground `Bash` calls the script makes together, before it awaits any of them (`Promise.all`), run at the same time (`Agent::bash_together`). Each is checked in turn first, guards, rules, hooks and prompts, then those let through run on their own threads, 8 at once, between one pair of rewind snapshots. A "No" at any of the prompts runs none of them. `cd DIR`, a background command and every call under an editor's terminal (ACP) stay sequential.

In `Auto` the reviewer judges the script once, before it starts, and its calls then skip the reviewer, as in Claude Code: one review where a 50-call script took 50. The reviewer sees the script's text, not the values it computes, so it is told to deny a script whose commands or edits cannot be told from that text, and that a value `$` interpolates is quoted as one argument, so a path read at run time does not make the command unknown. Deny rules, ask rules and `before_tool` hooks still see every call with its real input, and a call asks the user again once the mode leaves `Auto`. A script over `REVIEW_DETAIL_CHARS` is not reviewed as a whole; each of its calls is, as before.

A script's `Bash` calls run as written, because the script parses their output: no `rtk` rewrite, and `cat FILE` prints the file where a direct call would run as `Read` and return anchored rows; a `Read` deny rule on the file still refuses it. A `before_tool` hook matching `Code` reads the script from `input.code`.

Limits: 10 minutes of the script's own work, its JavaScript and its tool calls, not counting the time a permission prompt or `AskUserQuestion` waits for the user; 512 MB of JavaScript memory; no state kept between scripts; the session history holds only the `Code` call and its result, so a resumed transcript shows the script's row without its calls, as it shows an `Agent` row without the subagent's. The row is headed by the script's first line and, expanded, shows the whole script.

`run_in_background` starts the script in a child process, `agent --headless --parent <id> --script`, with the script on stdin where a subagent gets its task (`Agent::script_in_background`, `Agent::background_script`). The `Code` call returns the run's id (`sa-N`) at once, so the model answers the user while the script's commands run; the value arrives as a follow-up message when the script ends, `WaitForAgents` waits for it, `TaskStop` stops it, and `/tasks` lists it with its call count. The limit there is 2 hours. Nobody answers a prompt in the child, so the whole script is allowed first: full access, or `Auto` with the reviewer's one verdict; `Ask`, accept edits, plan mode, `--tools` and a script too long to review refuse `run_in_background`. Deny rules, ask rules and `before_tool` hooks still see each call, and a call an ask rule matches ends the script. A mode or plan change after the start does not reach the child. The child has a subagent's tools plus the web tools, runs the edit hooks itself and adds their failures to the value, and writes no rewind checkpoints, as a background subagent writes none. shortcut: the model picks the background when it writes the script; a script already running in the foreground cannot move there, so a message typed meanwhile waits for it.

## Home Screen widgets

`WidgetSet`, `WidgetList` and `WidgetDelete` keep small cards for the user's paired phone or tablet in `~/.agents/widgets.json` (`tools/widgets.rs`), with T3 Code's elements and limits: text, gauge, list, row, button and counter, 1 to 12 per widget, at most 50 widgets. `WidgetSet` without `id` creates a widget, with `id` replaces its title and elements; every change moves its `updatedAt` forward, and the widget links to the session that wrote it last. Agent's app serves the file to paired devices and writes their taps on toggleable lists and counters back into it, under the same lock (`widgets.json.lock`). The tools are offered only when `AGENT_FEATURE_FLAGS` names `home_widgets`, never to subagents, and never to a private session (`--no-session`), which cannot call them either. A file written by a newer version, or one that is not valid JSON, is never overwritten.

## Permissions

`agent/permissions.rs`. Four modes: `Ask`, `AcceptEdits` (edits in the workspace run without prompting), `Auto` (edits in the workspace run, a reviewer model approves the rest), `FullAccess`. `request_for(tool, input, files)` decides which calls need approval and under which `Kind`: `Command` (Bash), `Edit` (every file an edit call touches), `Subagent`, `Workflow`, `Web` (WebFetch, WebSearch with `includeContent`), `Mcp`, `Plugin`, and worktree moves. Everything else runs in every mode.

"Don't ask again" stores a `Grant` keyed by the request's key (a command prefix, a file, a workflow path) for the session. In `Auto` the reviewer sees the request capped at `REVIEW_DETAIL_CHARS`; a longer call is denied unreviewed, since a cut would hide its tail.

When the reviewer denies a call, the TUI keeps it among the last five denials. Ctrl+X O grants the newest one once and Ctrl+X Y for the rest of the session, then asks the model to retry it. `/auto-review` lists the denials and `/auto-review <n> [once|session]` grants one. The grant uses the denied call's grant key, so it covers that exact command or those files and nothing wider. A once grant is spent by the next call that runs on it. Deny and ask rules still win over the grant.

The prompt offers Yes, Yes and don't ask again, No, and "No, and tell the agent what to do instead" (keys `1` to `4`, or `y`, `a`, `n`). No and Esc deny the call and stop the turn. Option 4 opens a text field: the call is denied with the typed text as its result (`Decision::Redirect`) and the turn goes on. Tab on any option opens the same field for a note: a note on No works like option 4, a note on Yes reaches the model as a steering message after the call's result. Enter sends, Esc closes the field, and a pasted note keeps its line breaks. ACP has no field for a reason, so an editor's answer carries no note.

A subagent started from `Ask` or accept edits runs in `Auto` (`subagent::start`): the child has no UI to ask in, so the reviewer model approves its commands, not the user. The parent's prompt to start it says so ("They run commands and edits under the auto-mode reviewer"), so the user agrees to that before it runs. Deny and ask rules and `before_tool` hooks still apply in the child. An ask rule there is denied (`NO_ONE_TO_ASK`) without ending the child's turn: the child goes on without the call and names it in its answer, so the parent, which can ask the user, decides whether to run it. A background script never loosens: it refuses to start outside full access and `Auto` (above).

Who approves what, by the parent's mode. The parent always decides about the launch itself; after that the child's own calls go to:

| Parent mode | Launch of an Agent subagent or Workflow | The subagent's calls | Launch of a StartSession session | That session's calls |
|---|---|---|---|---|
| Ask | the user, told the children run under the auto-mode reviewer | the auto-mode reviewer | the user, told it runs in auto mode | the auto-mode reviewer; its own prompts wait in that session for the user (`agent attach`), and the parent is told |
| Accept edits | the user, as in Ask | the auto-mode reviewer | the user, as in Ask | as in Ask |
| Auto | the reviewer | the auto-mode reviewer | the reviewer, which denies a prompt the user did not ask for | as in Ask |
| Full access | runs | full access | runs | full access |

In every row a deny rule refuses the call and an ask rule is never answered by the reviewer. Esc in the parent stops its foreground subagents (killed 2 s later if still running); TaskStop stops a background one or a started session. When the parent's server exits it stops its subagents (a `/reload` keeps them); closing the terminal leaves the server, and its subagents, running. A started session is its own server and keeps running until it is stopped.

`permissions` in `settings.json` holds rules that outlive the session. `/permissions` shows them in a panel (`tui/permissions_panel.rs`): a Mode tab, Allow, Ask and Deny tabs that list each rule with its source, and a Session tab with this session's "don't ask again" grants. `a` adds a rule to the global `~/.agents/settings.json` once `check_rules` accepts it, and `d` deletes a global rule; a rule from a project's `.agents/settings.json` shows as read-only. `d` on a grant removes it, so the next matching call asks again. `/permissions <mode>` still sets the mode directly. The rules in `settings.json`:

```json
"permissions": {"allow": ["Bash(cargo test*)", "mcp__github__*"], "ask": ["Bash(git push*)"], "deny": ["Read(.env*)", "Edit(**/secrets/**)"]}
```

A rule is `Tool` or `Tool(pattern)`; `*` in the tool name matches any run of characters. The pattern is matched against the command (`Bash`), the URLs (`WebFetch`, `Video`) or the files (`Read`, the edit tools, and for `Grep` its `path` and every file a folder search reads, as `rg --files` lists them with the call's `hidden`, `glob` and `type`). In a command or URL `*` matches anything. A file pattern is an edit-hooks glob: without a slash it matches the file name, otherwise the path from the working directory, or an absolute one when it starts with `/` or `~/`. Deny beats ask beats allow. Deny refuses in every mode, `FullAccess` included; ask prompts the user in `Ask` and `Auto` whatever was granted; allow runs the call in `Ask` and `Auto`. Deny and ask also test each part of a chained command, and allow never covers a command that chains, substitutes or redirects, so `Bash(cargo test*)` does not approve `cargo test; rm -rf ~`. A deny or ask rule on an MCP tool can name one parameter as `<param>:<glob>`, for example `mcp__github__create_pull_request(repo:acme*)`: it matches when the call's top-level parameter `repo` is a string, number or bool whose text matches the glob, with `\` read as `/`. A missing parameter, `null`, a list or an object matches nothing, so the call falls through to the other rules. With `"allow": ["mcp__github__*"]`, such an ask rule still prompts for the matching repositories and a deny rule blocks them. An allow rule cannot take a parameter, since an allow rule must cover every parameter of the call. `before_tool` matches take the same form. A rule that does not parse stops the agent at start (`permissions::check_rules`). Rules are not a sandbox: a deny rule for `Read` does not stop a shell command that reads the same file, or a `Grep` over the directory that holds it, and a command pattern does not see through `sh -c`, a variable or `$(...)`.

### before_tool hooks

`before_tool` in `settings.json` runs a command before a tool call and can refuse it:

```json
"before_tool": [
  {"match": "Bash(git push*)", "command": "~/bin/check-push {call}"},
  {"match": "Edit", "command": "test ! -e .release-freeze"}
]
```

`match` is a permission rule, matched the way a deny rule is. The command runs in the session's directory with a 10 s limit, in every mode and for tools that never ask. `{call}` is the path of a private file holding `{"tool", "input", "cwd"}`, removed when the command ends. Exit 0 lets the call go on to the rules and the mode. Any other exit, or the time limit, refuses it: the model reads `Blocked by the before_tool hook "<command>":` and the first 4000 characters of the output. The hook's own command is not permission-checked (`Agent::before_tool_refusal`).

### PostToolUse hooks

`PostToolUse` under `hooks` in `settings.json`, in Claude Code's format, runs a command after each tool call that ran (`Agent::post_tool_hooks`). It gets the call as JSON on stdin; `tool_response` holds `output` and `is_error`, because it also runs after a call that failed. It does not run after a call that a rule, a hook, plan mode or the user refused, nor once Esc stopped the turn. A background command counts as done when it starts. A `cat FILE` that runs as `Read` is `Read` to both `PreToolUse` and `PostToolUse`.

The hook's `additionalContext`, its stderr on exit 2 and the `reason` of `"decision": "block"` go to the model after the tool result. For a call inside a `Code` script they follow the result of the script, so the script parses only what the tool returned.

A rewind can undo changes a hook makes inside the snapshots of a `Bash` or edit call. This includes `cat a.txt` run through `Bash` as `Read` when a hook matches `Read`. A direct `Read` call and `cd DIR` take no snapshots, so a rewind leaves their hooks' changes in place.

## Edit hooks and language servers

After each edit the result carries two kinds of feedback: new diagnostics from a language server started for the file's language (`agent/lsp.rs`, configured in settings), and the output of the `onStop` commands in the nearest `.agents/edit-hooks.json` (`agent/edit_hooks.rs`, format in [configuration.md](configuration.md)). Hooks for every file edited this prompt run again when the turn ends; failures go back to the model for a bounded number of fix rounds (`edit_hooks::report`).

## Tool compatibility and Claude Code migration

`agent` shares tool names with Claude Code (`Read`, `Write`, `Edit`, `NotebookEdit`, `Grep`, `Glob`, `LSP`, `Bash`, `TaskOutput`, `TaskStop`, `WebSearch`, `WebFetch`, `Agent`, `AskUserQuestion`, `EnterPlanMode`, `ExitPlanMode`, `Skill`), but several schemas, failure modes and runtime gates differ. A call with a parameter the tool does not have, such as `Grep`'s `head_limit`, is refused with the parameter's name instead of ignoring it. `Agent`'s `subagent_type` takes the name of a file in `.agents/agents/` or `.claude/agents/`; Claude Code's built-in types, such as `general-purpose`, are unknown here:

| Area | `agent` behavior & inputs | Failure modes / gates | Replay & adapter notes |
|---|---|---|---|
| `Read` | Returns 4-letter line anchors (`ABCD│text`), PDF text via `pdftotext`, or image blocks. | Refuses missing/unreadable files and directories; oversized images are shrunk or rejected. | Anchors are session-wide in memory; replaying an anchor-scoped edit requires the same anchor registry state. |
| `Edit` / `ReplaceLines` / `InsertLines` | `Edit` accepts exact `old_string`/`new_string` (with optional `replace_all: true`), batched `edits`, or anchor-bounded `replace_from`/`replace_to`. | Rejects non-unique `old_string` (without `replace_all`), missing matches, or retired/unknown anchors when a file changed since the last `Read` (stale edit protection). | Stale edits fail loudly instead of overwriting; transcripts from Claude Code using `old_string`/`new_string` map directly, while `ReplaceLines`/`InsertLines` are `agent`-specific. |
| `Grep` / `Glob` / `LSP` | `Grep` wraps `rg` (`pattern`, `path`, `glob`, `type`, `-i`, `-A`/`-B`/`-C`, `limit`, `hidden`, `multiline`); `Glob` matches file paths below `path` and lists the newest first; `LSP` queries configured language servers. | `Grep` validates required `pattern` and clamps context/match limits; `LSP` requires a configured language server for the file's extension. | `Grep` output includes 4-letter anchors per matching line. |
| `Bash`, `TaskOutput`, `TaskStop` | `Bash` runs `sh -c` (or PowerShell/cmd on Windows) with optional `run_in_background: true` (returns `bt-N`), `rtk` rewrite, and `tools/guard.rs` safety refusals. `TaskOutput` polls/blocks (`timeout` ms); `TaskStop` terminates the process group. | Destructive `rm`, blind `sleep`, `sed -i` outside scratch dirs, and chained `gh pr merge` are refused before execution. Background results arrive asynchronously as follow-up messages. | Background task IDs (`bt-N`, `sa-N`) are ephemeral per process; a resumed session does not re-attach to exited background shells. |
| Plans, questions, todos | `EnterPlanMode`, `ExitPlanMode`, `AskUserQuestion`, `Todo`, `Goal`. | Declining an `AskUserQuestion` ends the turn, as in Claude Code. `-p`/`--json`/`--headless` runs have nobody to answer, so they do not offer it or `EnterPlanMode`, nor the tools with `needs_ui: true`: `StartSession`, `delegate_task`, `RequestHandoff`, `Cron*`, `ScheduleWakeup`, `PushNotification`, `Page`. | `Goal` requires non-empty `evidence` for `complete` and `impossible`. |
| Web, media, pages, Code Mode | `WebSearch` (native provider search or SearXNG/DDG fallback), `WebFetch` (local fetch of any URL, with or without a WebSearch first), `GetSearchContent`, `Video`, `ImageGenerate`, `Page`, `Code`. | `ImageGenerate` is only offered when an account has an image model; `Code` requires `"code_mode": true` in global `settings.json`; `Page` requires a UI (`needs_ui: true`). | Scripts inside `Code` record only the outer `Code` call and its return value in the session journal, not each inner tool call. |
