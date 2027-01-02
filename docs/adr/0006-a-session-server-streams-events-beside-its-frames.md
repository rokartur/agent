---
status: accepted
---

# A session server streams events beside its frames, on the same socket

ADE's window (M13 in `plans/ade.md`) attaches to sessions that run in `agent serve` (ADR 0001) and shows them as a chat, so it needs the session's events, not the frames the TUI draws. A client asks for events in its hello: it lists `"capabilities": ["events"]` and sends no terminal size. From then on the server sends that client no frames, only one line per event, `{"seq": n, "update": {..}}`. The `update` is the ACP `session/update` object that `agent acp` already makes from the same `agent::Event` (`Turn::session_updates`, `cli/src/acp.rs:761`); the TUI loop gets those events as `Msg::Agent` (`cli/src/tui/mod.rs:146`). A request that waits for the user, a permission (`session/request_permission`) or a question (`elicitation/create`), goes out as `{"seq": n, "request": {..}}` with an id. A turn opens with `{"seq": n, "turn": "start", "by": client}`, after the prompt's `user_message_chunk`, and closes with `{"seq": n, "turn": "end", "stopReason": .., "error": ..}`: ACP ends a turn with the answer to `session/prompt`, which this stream has no request for. `by` names the window whose prompt started it, so that window does not show the prompt twice. The window sends `{"prompt": ..}`, `{"cancel": true}` and `{"answer": {"id", "result"}}`.

The framing stays ADR 0001's: one JSON object per line (`cli/src/tui/wire.rs`), on the same socket, through the same listener over the tailnet (ADR 0002). A window on another computer needs nothing new.

**Background shells.** `{"shells": ["bt-1", ..]}` names the background commands that run now. It has no `seq`: the server sends it when the list changes and again after each replay, so a window always replaces what it had. A window that does not know the line ignores it.

**Resume (mechanic 6).** `seq` counts the events of one server process from 0. The server's first line, `{"server": pid}`, already names that process. The server keeps the session's events in memory. A window that reconnects puts `"resume": {"server": pid, "seq": n}` in its hello and gets every event after `n`, each once. In a replay or a resume, neighbouring pieces of the agent's text, or of its thoughts, come as one line with the `seq` of the last one, so `seq` always grows but can skip numbers. When the pid is not this process (the session ended and was reopened in a new server) or the events after `n` are gone, the server says so and replays the session from its saved history. Either way the server's reply, `{"server": pid, "client": id, "capabilities": [..]}`, is followed by `{"session": id, "replay": bool}`, the events, and `{"live": true}`. The server keeps its events as the saved history turned into updates plus everything since, and starts over on /resume, /clear and a rewind, sending every window a replay.

**Capabilities (mechanic 18).** The hello and the server's reply each carry a list of names. A feature works only when both sides list it. A client that does not list `events` gets frames, as today. Every field is optional with a default. `PROTOCOL` (`cli/src/tui/wire.rs:18`) is bumped only for a change no capability can cover, because a bump refuses every client of another release (`cli/src/tui/server.rs:185`).

**Lent tools.** A window that lists `client_tools` puts MCP servers in its hello, as `"mcp_servers"` in ACP's form. The session offers them to its model until that window leaves; the last window to lend some replaces the ones before. ADE lends its pull request, issue and secret tools this way, to sessions on its own computer only: the servers are processes there, and their token is for one session. The session server and the listener hold to that for any client: the listener removes `client_tools` and `mcp_servers` from a hello that comes over the tailnet, and the session takes lent tools only from a window that also lists `plugin_status`, which older listeners remove too. A window under `max_mode` may lend tools: it is a process of the same user, and could start them itself.

The cost: the server keeps the session's events in memory. A window and a terminal attached to one session share its turn and its waiting requests, but not the text being typed. An event client has no size, so it does not count for the smallest attached size the frame is drawn at (`cli/src/tui/attached.rs:114`).

## Considered options

- Full ACP JSON-RPC on the socket, so ADE's `acp` adapter works unchanged: ACP has one client per session and starts with `initialize` and `session/new` or `session/load`, which does not fit a running session with several clients. ADR 0001 already rejected ACP between the TUI and the server. Only ACP's update objects are kept.
- An event format of our own: a second mapping from `agent::Event` beside `session_updates`, while ADE's event model already follows ACP's kinds (`ade/src/event.rs:1`).
- A second socket per session for events: two connections to find, keep alive and pass through the listener, for one session.
- An `agent acp` process on the same session: the session lock (`cli/src/agent/session.rs:17`) makes a second process work on a copy, and a terminal attached to the server would not see the window's turns.
- The window shows the server's terminal frames, as ADE's `terminal` adapter does: it works today, but gives no chat view.
- A `PROTOCOL` bump for events: every terminal and listener of an older release would be refused. A capability keeps them working.
- `seq` saved with every event in the session file, so resume survives a new server: streamed chunks are not saved today, and saving them means a write per chunk.

## Settled with it

1. The server is the only copy of a thread in `agent serve`. ADE keeps none of its own for such a session: after a replay it drops what it showed and draws the replay.
2. The server keeps every event of the session in memory, no cap. The session's history is already in that process's memory as the agent's context; a cap waits for M13's memory measurement (#416).
3. The first answer wins, from any client. The server then sends every client `{"seq": n, "resolved": id}`, so the others close the request.
4. A window that also shows a terminal pane of the session opens a second connection for its frames. No `frames` capability.
5. The window sends only prompt, cancel and answer. Permission mode, model, steer and queue each come later as their own capability, when the window gets that control.
6. ADR 0002 stands: one tailnet, one trust level, no per-device scopes. M13's check "a device with only `read` is refused a prompt" is dropped from the plan.
7. A client is a terminal or a window attached to a session server (`GLOSSARY.md`).
8. The listener stays a pipe for bytes. A client learns the server's capabilities from the server's reply to its hello, before any event or frame.
