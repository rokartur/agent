# Sessions

A session is one JSONL file, `~/.agents/sessions/<id>.jsonl`, appended to as the conversation goes. Nothing is rewritten: rewind, compaction and resets are entries too, and `Session::history` (`agent/session.rs`) replays the file top to bottom into a `History`.

## Journal entries

`type` | Written by | Replay
---|---|---
`session` | first entry: `id`, `cwd`, `model`, `timestamp` | identifies the file in `/resume` |
`session_info` | `/rename-title` and the auto title | `name` |
`parent` | a subagent | hides the session from `/resume` and `--continue` |
`message` | every user and assistant message, Anthropic block shape | pushed to `messages` |
`usage` | every reply: tokens, cost, `provider`, `account`; for cache analysis `thread` ("create"/"continue"), `cleared_through` (the cut's tool use id), `first_iteration` (usage before a server tool loop) | last account per provider, so a resume keeps it |
`spent` | per user command: input, output, ms | footer totals survive a resume |
`tool_time` | per tool call: `id`, `name`, `ms` | ignored |
`bad_tool_input` | a tool call whose JSON input did not parse | ignored |
`tool_checkpoint` | `index`, `before`, `after` snapshot trees around one tool call | `checkpoints` |
`checkpoints_reset` | a worktree move | clears `checkpoints` |
`rewind` | `index`; `summary` after "Summarize from here" | truncates `messages`, drops later checkpoints and compactions; the prompt recorded at `index` carries the summary |
`compaction` | `cut`, `summary` | the provider sees the summary instead of `messages[..cut]` |
`condense` | refs and summary from sessions before old tool results were cleared | ignored |
`goal`, `plan`, `todo` | the tools of the same name | restored state |
`extra_dirs` | `/workspace` | restored list |

Indexes in `rewind`, `tool_checkpoint` and `compaction` are message indexes. Two processes writing one file would interleave, so a second process opening a session copies it instead (`Session.forked_from`); the open file holds a lock for that.

## Resume, continue, clone, import

`-c` opens the newest session whose `cwd` is the current directory; `-r [id]` any session by id prefix or from a list. `/clone` copies the file to a new id at the current position, with the session's pages. `/import file.jsonl` copies a file agent's `/export` wrote into the sessions folder and resumes it. Its first line must be the header `{"type":"session","id":...}` with an id of letters and digits; the id becomes the file name. Anything else is refused with the reason, and the sessions folder stays as it was: a plain-text transcript (such as Claude Code's `/export`), a Claude Code session log from `~/.claude/projects` (its lines carry `sessionId`), or another JSONL file. An id already in the folder is not replaced. `/export [path]` writes this session to a new file, never over an existing one: `.jsonl` by default (`session-<id>.jsonl` in the working directory), the file `/import` reads, or `.md` for the conversation as plain text, which cannot be imported. Neither command migrates configuration: Claude Code's `/import` copies settings, while agent reads Claude Code instructions, skills and commands where they are (see `context_source`).

`prune_sessions` in settings deletes files untouched this long at start, with the session's folder of pages and workflow runs; an open session holds its lock and stays.

## Rewind

Esc Esc on an idle session, or `/rewind`, lists `RewindPoint`s: every user prompt with its index. Picking one asks what to restore (`RewindScope`):

- Restore code and conversation (`Agent::rewind`): truncates the conversation and, inside a git repo, restores the work tree from the checkpoint snapshots (`agent/snapshots.rs`): a private repo under `~/.agents/snapshots` holds a tree per tool call that edited files. Ignored files are not stored. Files changed since the agent last wrote them are left alone and listed (`RestoredFiles`).
- Restore conversation, keep the files (`forget_from`): truncates the conversation only.
- Restore code, keep the conversation (`restore_files_only`): restores the files the same way and keeps every message; the next prompt tells the model which files went back.
- Summarize from here (`summarize_from`): summarizes the chosen prompt and everything after it with the compaction prompt, drops those messages and sends the summary with the next prompt. Both go into one `rewind` entry, so a resume keeps the summary, and going back to that same place keeps it too. Earlier messages stay as they were, and files stay.
- Never mind closes the panel. Esc goes back to the list of prompts.

An attached window sends the same choice as the `rewind` control (`tui/controls.rs`): `nth`, `expected` and either `files` (the first two) or `scope`, `code` or `summary` (the last two). `summary` answers after the model did; `{"cancel":true}` ends it and the conversation stays.

## State transfer guarantees and `/branch` vs `/fork`

| Operation | Messages | Working-tree files & index | Untracked files | Session permissions & grants | Running jobs (shells/subagents) | Session ID |
|---|---|---|---|---|---|---|
| `/clone` (alias `/branch`) | Copied up to current position | Unchanged (same checkout) | Unchanged | Same session settings; "don't ask again" answers are not copied | In a terminal the copy takes the session's place, so they keep running and report to it. In the window the copy is a thread of its own, and they stay with the original | New ID; original journal stays intact |
| `agent attach` / `/attach` | Same live server state | Same checkout | Same | Shared live session grants | Shared live jobs on the server | Same ID |
| Rewind (code + conversation) | Truncated to chosen prompt | Restored from private snapshots for agent-edited files; concurrently user-edited files are left alone and listed in `RestoredFiles.kept`; git index is not rewritten | Non-ignored untracked files edited by tools are removed/restored; gitignored files are not snapshotted | Unchanged | Unchanged | Same ID |
| `/env <host>` | Fresh session on target host | Target host's checkout | Target host's files | Target host's settings | None (old local server exits if unused) | New ID on target host |
| `/move <host>` | What the transcript shows of the prompts and replies, newest first up to the size limit. Tool calls, hidden context, thinking and usage records stay in the journal here | Git bundle of `HEAD` + branch + staged & unstaged patches applied on target (refused if target checkout is dirty or source has merge/rebase/cherry-pick in progress) | Part of the unstaged patch. Ignored files, `.env*`, private keys, `.npmrc`, `node_modules` and the like stay. Over 50 MB or something that looks like a credential in the conversation or a file refuses the move | Target host's settings; no grants | Not transferred (source server exits after handoff) | Same ID resumed on target |
| "Continue on another machine" in the window | As `/move`, with what the subagents reported | The same `HEAD`, index and changes in a worktree of its own under `~/.agents/app/worktrees`, on the branch when no other checkout there has it; subagents' branches arrive as `t3code/moved/…`. The target's own checkout is left as it is | As `/move` | As `/move`, and never more than the mode the window had | Must end before the move | New ID on target; the thread here stays, read-only |
| `/handoff` | Fresh session seeded with handoff summary | Same checkout | Same | Same settings; fresh grants | Keep running in the same server and report to the new session | New ID |

**`/branch` vs `/fork` distinction:** In Claude Code, `/branch` switches the active conversation into a branched copy while `/fork` can refer to a background fork. In `agent`, `/branch` is an alias for `/clone` (continues in a new copy while leaving the original untouched). `/fork` is intentionally not aliased to `/clone` until a separate background-fork semantics exists.

## Compaction and clearing old tool results

Two mechanisms shrink the provider's view, both keep the originals in `messages`:

- **Compaction** (`Agent::compact`): one summary replaces everything before `cut`. Runs on `/compact [note]`, `/handoff`, and automatically when context tokens pass `context_window - reserve_tokens` or the server refuses the request as too large (413). The summary prompt is `SUMMARY_PROMPT` in `agent/compaction.rs`; `keep_recent_tokens` stays verbatim. With `precompute_compaction` on, `start_precompute` sends the summary request on a background thread after a reply with tool calls (in the TUI, after any reply) that leaves the context within `precompute_ahead` (an eighth of the limit, 60,000 tokens at most) of that limit, and `compact` swaps in that summary instead of waiting for a new one; the messages after its cut stay verbatim. `compact` summarizes on the spot when the background request failed, `/compact` came with a note, or the context grew more than twice the head start past it. A rewind or a session change drops it.
- **Clearing** (`agent/condense.rs`, setting `condense.enabled`): the results of the oldest tool calls up to a cut are cleared; the model runs a call again when it needs one. The cut (`Agent::cleared_through`) moves to all but the newest 10 clearable calls only when the prompt cache is cold (`cache_ttl` since the last reply): any move rewrites the cache from the system prompt on, and on a warm cache that cost more than it saved, near compaction too. The request carries an edit whose `keep` grows with every call, and `api::request::clear_tool_uses` applies it for every provider, so the same results are cleared in each request. Anthropic's own `clear_tool_uses_20250919` is not used: its cleared set moved between requests and rewrote the cache. On Anthropic a move of the cut drops the thinking after it (`drop_block`), so the cut does not move while a tool call is open (the last message holds tool results). `PROTECTED_TOOLS` and results under 500 chars are never cleared. Research and measurements: `docs/condense-upstream.md` at the repo root.

`/context` shows how the window splits across system prompt, tools, messages and summaries (`agent/context.rs`).
