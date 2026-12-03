---
status: accepted
---

# The session server draws the sessions sidebar

The sidebar that lists the user's sessions is drawn by the session server the terminal is attached to, as columns left of its own frame, and picking a session moves the terminal there the way /attach does: the server tells the client `{"attach": pid}` for a server on its host, or `{"goto": {"environment", "session" and/or "cwd", "resume"}}` for a session on another computer, a new one there, or a saved one resumed there, and the client connects to it. Every session keeps its own `agent serve` process (ADR 0001), so a session the terminal leaves runs on and the next one's state is untouched.

Each server writes what its row shows to `~/.agents/serve/<pid>.json` next to its socket: working, waiting for a permission or an answer, finished while no terminal watched, and its lines added and removed against HEAD. The sidebar reads these files for the servers on its host every second, and the tailnet listing carries them for the other computers. Remote listings and the saved sessions are read every 10 s off the UI thread, and only while the sidebar shows with a terminal attached: on-demand reads would leave a remote session's state stale exactly while the user watches it.

## Considered options

- A client-side multiplexer that keeps a connection to every session and draws the sidebar itself: live frames for every session, but the client would have to merge frames, route keys and mouse, and speak a new protocol to every server.
- Extending the peer card with the sidebar state: the card is written by the agent, which knows nothing of panels or attached terminals, and every card reader would parse fields it does not use.
- Only the sessions on this computer: the user works across computers with /env, and the tailnet listing already reaches them.
