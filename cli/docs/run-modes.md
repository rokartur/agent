# Run modes

`main.rs` parses the flags into a `Setup` and picks one of five loops.

| Mode | Flag | Output | Tools needing the user |
|---|---|---|---|
| interactive | none | TUI in a session server, `tui::run` | ask in any attached terminal |
| print | `-p` | the answer on stdout | fail: `Agent.interactive` is false |
| json | `--json` | suppresses text streaming; prints one JSON summary (`Agent::summary`: `session_id`, `model`, `turns`, `tool_calls`, `usage`, `final_output`, or `{"error"}`) | fail |
| headless | `--headless` | JSONL: `tool`, `session`, `usage`, `done`, `error` | fail |
| acp | `agent acp` | JSON-RPC 2.0 lines, `acp.rs` | forwarded to the editor |

`-c` and `-r` resume in every mode, and in the interactive one attach to the session when its server still runs; `--no-session` skips the journal; `--tools` narrows the tool list; `--account` pins an account; `--trust` trusts the project for the run.

## Automation contracts and Claude Code migration

Scripts migrating from Claude Code's `-p` / `--output-format json|stream-json` map onto `agent`'s non-interactive modes as follows:

| Surface | Claude Code | `agent` CLI | Notes |
|---|---|---|---|
| Plain text | `-p` | `-p` (or piped stdin without `--json`/`--headless`) | Streams assistant text to `stdout`; tool calls (`· Name …`), notices, edit-hook reports and permission denials go to `stderr`. |
| Final JSON | `-p --output-format json` | `--json` | Suppresses text streaming; emits one JSON line on `stdout`: `Agent::summary` (`session_id`, `model`, `turns`, `tool_calls`, `usage`, `final_output`) on success, or `{"error": "..."}` on failure/cancellation. |
| Incremental JSONL | `-p --output-format stream-json` | `--headless` | Emits one JSON object per line on `stdout`: `session` (`path`), `tool` (`name`), `progress` (`id`, `text`), `message` (`to`, `text`), `usage`, and terminal `done` (`answer`) or `error` (`message`). |
| Editor / host RPC | SDK / IDE bridge | `agent acp` | Bidirectional JSON-RPC 2.0 over stdin/stdout; host approves tools via ACP permission requests. |
| Exit status | `0` ok, non-zero error | `0` ok, `1` runtime/model/cancelled error, `2` CLI flag/usage error | Once the session starts, `--json` and `--headless` emit a parseable terminal JSON error line on `stdout` before exit `1`; pre-loop startup/auth errors write to `stderr` and exit `1`. |
| Stdin | Prompt text / stream-json | `-p` / `--json`: prompt text when no positional prompt is given. `--headless --parent`: JSON string lines (first line = task, subsequent lines = steering messages). | Empty prompt in `--headless` emits `{"type":"error","message":"Headless mode needs a message."}` and exits `1`. |
| Host approvals | Approval callbacks / `--permission-mode` | `-p` / `--json`: permission prompts are auto-denied (`stderr` notice; use `--auto` or `--full-access`). `--headless`: permission prompts return `NO_ONE_TO_ASK` redirect so the turn can continue without hanging. `agent acp`: forwarded to the host. | Deny/ask rules in `settings.json` still apply in every mode. |
| Budget limits | `--max-budget-usd` / `--max-turns` | Per-goal `token_budget` (`Goal(action: "create", token_budget: N)`), `PRINT_BACKGROUND_CEILING` (600 s idle wait for background subagents in `-p`/`--json`), and account quota limits (`accounts.switch_at_percent`). | No `--max-budget-usd` or `--max-turns` CLI flag yet. |

**Unsupported Claude Code SDK features (adapter decision):** Schema-constrained structured output (`--json-schema`), `--output-format stream-json` token-by-token text deltas, and external HTTP/stdio approval callbacks in `-p`/`--json` are not implemented. Scripts needing interactive host approvals should use `agent acp` rather than adding a bespoke `-p` callback protocol; a thin wrapper script can translate `--headless` JSONL events if a caller expects Claude Code's `stream-json` envelope.

## Session servers

An interactive `agent` starts `agent serve` with the same flags (`serve.rs`) and attaches to it. The server runs the session and the whole TUI, and listens on `~/.agents/serve/<pid>.sock`, mode `0600` in a private directory (on Windows, the profile directory's ACL). Each terminal sends a hello with its size and terminal variables, then one JSON line per key, mouse, paste, resize or focus event; the server answers with `{"server": pid}`, then `{"output": ...}` frames, a `{"ping": true}` after 5 s without one and, at the end, `{"exit": ...}` with the text the terminal prints after leaving the screen (`tui/wire.rs`, `tui/server.rs`, `tui/client.rs`). What happens on the user's computer, the terminal does, since in a remote session that is not the server's: the server asks it to `{"copy": text}`, `{"open": url}` or `{"paste_image": true}` (Ctrl+V), and a pasted path of an image file, or one the terminal types as keys (VS Code's drop), arrives as a paste with the file's bytes, read where it was dropped. The server rebuilds each image block from the bytes before it reaches the model. Every attached terminal gets the same frame, sized to the smallest of them, and shares one editor; a permission prompt answered in one closes in all.

Closing a terminal detaches it, and so does `/detach`; quitting (`/quit`, Ctrl+C twice, Ctrl+D) ends the session for every terminal. `agent attach [id]` lists the running sessions from their cross-session cards and attaches to one; with an id no server holds it opens the saved session like `agent -r <id>`. Inside a session, `/attach` lists the other sessions on its computer with name, directory and state: Enter answers `{"attach": pid}` and the terminal moves to that server, `x` twice sends it SIGTERM. In a session started with StartSession, `/back` moves the terminal the same way to the session that started it, found by its `first_session` among the cards on this computer. On Windows, stopping terminates the server; its children end through the job object. A server with no terminal, no turn and no background work exits after `unload_idle_sessions_after_minutes` (default 30, 0 never, "Unload idle sessions after" in `/config`), unless StartSession started it: that one stays, also after a `/reload`, until its orchestrator stops it with TaskStop or you quit it (`App::unload_after`). A `delegate_task` session carries `--delegated` and unloads like one you opened. Its stdout and stderr go to `~/.agents/serve/<pid>.log`, removed on a clean exit and kept for a week after a crash.

`/reload` waits for the turn, refuses while background shells, subagents or workflows run, and on a release build installs a newer release like `agent update`. Then the server hangs up its children, reaps them, and execs `agent serve --resume <id>` with its model, effort, mode, trust, `--started-by` and `--delegated` on the same pid, in the session's cwd (`reload_args` in `tui/worker.rs`, `reload_server` in `main.rs`). Exec closes the session file's lock, so the new server resumes the session instead of forking it, and everything read at start loads again: skills, prompts, settings, plugins, MCP servers, AGENTS.md. It sends no goodbye: each terminal sees its connection drop and reconnects to the same pid once it listens (`listening_again` in `serve.rs`; a remote one through `reconnect`, whose `{"reattach": pid}` the listener holds until the server listens). Windows has no exec, so there `/reload` only names `agent --resume <id>`.

Up to eight sessions started by agents can run at once in the same user profile on a computer. Idle ones count, since they stay loaded: each takes the memory of a session server until it is stopped. A start over the limit is refused, and the refusal says how to free a place. The `subagents.max_sessions` setting can lower the limit for each starting session. Interactive sessions that you start yourself do not use these slots. A remote start counts on the computer where the new session runs. SendMessage and TaskStop to a session that is saved but not running say so and name `agent --on local --resume <id>`; they do not start it (`peers::not_running`).

## Remote environments

`agent serve --tailnet` (`tailnet.rs`) runs only with `serve_tailnet` on. It binds the addresses `tailscale status` gives this computer, on `tailnet_port`, and for each connection runs `tailscale whois` on the peer and admits only an untagged device of this computer's own user. The client runs the same check on the host before it sends anything. A connection sends one request line, `{"list": true}`, `{"attach": id}`, `{"start": {"cwd", "args"}}` or `{"reattach": pid}`, with its `protocol` and `version`. Every reply carries the listener's own, so on a mismatch the client names the side to update. After `{"ok": true}` the listener relays bytes between the TCP connection and the session's Unix socket, and the session wire runs through unchanged. A start runs the same find-or-start as a local `agent` (`local_session` in `main.rs`) in the requested directory, or in the host's home when that does not exist; then the session starts with `--missing-cwd <dir>` and opens with a notice that names it. Both ends turn on TCP keepalive, so a peer that sleeps without closing detaches in about a minute. A client that hears nothing for 15 s, or whose connection closes without an `exit`, keeps the screen and sends `{"reattach": pid}` with the pid from `{"server": pid}` until the host answers (`reconnect` in `serve.rs`). The new attach gets a full frame, so the terminal shows what it missed; keys typed while it reconnects are dropped, since the screen they answer is stale.

`--on`, `default_environment`, `/env` and `agent attach` are the client side (`serve.rs`). The hello names the terminal's environment and its `environments`; `/env <name>` answers `{"switch": name}`, and the client starts a new session there. A session that never got a message and has no other terminal ends at that point. `agent attach` asks every environment in parallel and saves each answer to `~/.agents/environments.json`, so an environment that does not answer still lists its last sessions, greyed out and not selectable.

`/move <name>` moves the thread itself (`move_thread.rs`). A merge, rebase or cherry-pick in progress refuses it. The session packs its checkout: a git bundle of HEAD, its branch name, a patch of the staged changes, a patch of the unstaged ones and a tar of the untracked files, with the session file beside them. rsync copies the pack to `/tmp` there, a project missing there first as a whole, and the listener's `{"move_in": ..}` checks out the bundle on the branch, applies both patches, unpacks the tar and saves the session file. A checkout there with changes of its own refuses the move. Then every terminal gets `{"goto": .., "resume": true}`, resumes the thread there, and the session here ends.
`agent connect --on <host>` (`tailnet::connect_command`) is ADE's way to a session server there: it makes the same `start`, `attach` or `reattach` request a terminal does, then relays its stdin and stdout to the server, so the window speaks ADR 0006's event stream as it does to a local socket. It ends after 15 s without a line, which the window takes as a dropped connection and resumes by `seq`. `agent connect --hosts` lists the other computers, `<name> online|offline` a line, for the window's agent menu. A `usage_update` also carries the limits of the account in use, in `_meta` as Claude Code's bridge sends them (`_claude/rateLimit`), each time they change. Claude's weekly window of one model (`seven_day_fable`) is not in its replies, so an attached window makes the server ask `/api/oauth/usage` for it, at most every 30 minutes.
`agent service` (`service.rs`) writes a launchd agent (macOS) or a systemd user unit with lingering (Linux) that runs `agent serve --tailnet` with the installing shell's `PATH` and starts it again when it exits. Session servers run in their own process group (`process::command`), and the unit sets `KillMode=process`, so a restart ends only the listener. An update calls `service::restart_if_installed`, so the listener runs the release its clients do.

## Subagents

`Agent` and `Workflow` run child processes of the same binary with `--parent <id> --headless`, the task as JSON string lines on stdin (`agent/subagent.rs`). A child has no `Agent`, `Task*`, web, `AskUserQuestion`, plan or worktree tools; `--explore` leaves only read and `rg`, `--web` keeps the web tools, and with `--script` the task is a Code script the child runs with no model (`Code` with `run_in_background`, see [tools.md](tools.md#code-mode)). The swarm prompt (`.agents/swarm-prompt.md` up to the git root, then `~/.agents/swarm-prompt.md`, then the built-in) goes ahead of every task. A child's session file carries a `parent` entry, so `/resume` hides it and `/tasks` opens it.

A background run's answer queues as a `FollowUp` for the next turn; `WaitForAgents` withdraws the ones it waited for. `SendMessage` to a finished run restarts it on its own session file.

## Workflows

`Workflow` runs a JavaScript script in an embedded QuickJS sandbox (`agent/workflow.rs`): no filesystem, shell or network, only `agent`, `parallel`, `pipeline`, `phase`, `log`, `args`. Each `agent()` call spawns a subagent as above. Runs are listed in `/workflows`, saved scripts in `~/.agents/workflows/`, and a saved one can be run by name through `/<name>`.

## Cross-session messaging

Each session server listens on `~/.agents/peers/<pid>.sock` and describes itself in `<pid>.json` (`agent/peers.rs`). `ListAgents` reads the json files; `SendMessage` to a session writes one JSON line to its socket, which arrives as a message or, with `notify_when_idle`, as a notice when that session goes idle.

## Goals (`/goal`)

`/goal <objective>` (or `Goal(action: "create")`) keeps re-prompting the agent across turns until the goal reaches a terminal state (`tools/goal.rs`).

- **Completion contract:** `agent` relies on the acting model rather than a separate evaluator. Calling `Goal(action: "complete", evidence: "...")` requires non-empty `evidence` (commands, checks, or outputs proving the done criteria); an empty or missing `evidence` field is rejected and leaves the goal `active`.
- **Impossible goals:** `Goal(action: "impossible", evidence: "...")` requires a non-empty explanation of the blocking condition, marks the goal `impossible`, and stops further re-prompting.
- **User override:** `/goal done` marks the goal `complete` with decision source `user (/goal)`.
- **Visibility & resume:** `Goal(action: "get")`, `/goal` (with no arguments), and resumed session journals show the `status`, `decision_source` (`acting model (self-reported)` or `user (/goal)`), and `evidence` (legacy completed entries without recorded evidence render as `unverified`).
- **Pausing & background work:** `Esc` or reaching `token_budget` pauses the goal (`paused`); running background shells or subagents put the goal in a waiting state until they report back.

## TUI

`tui/mod.rs`: `App` holds the transcript, the editor, the open `Panel` and the settings. The event loop takes `Msg` from one channel (attached terminals and their input events, agent events, worker results, plugin and MCP changes) and sends `Command`s to the worker. Slash commands are the `COMMANDS` table: each is `MidTurn::Runs` (works while the agent works) or `MidTurn::Waits` (queued until the turn ends). `/hotkeys` prints the key table from the same source the handler uses.

Trying a change without touching your own setup: `cargo build && tui run t "env HOME=/tmp/agent-home $PWD/target/debug/agent"`.
