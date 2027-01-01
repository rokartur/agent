---
status: accepted
---

# ADE stops the session server of an idle session

A session server outlives its clients (ADR 0001) and unloads by itself after `unload_idle_sessions_after_minutes` without one. ADE stays attached to every session opened since it started, so that time never began: each opened session kept a process, with its whole history in memory, until 30 minutes after ADE quit. ADE now asks such a server to stop once the session is idle for `hibernate_minutes`, the setting that already releases its other agents. The next prompt, message, automation or look at the session starts a server with `--resume`.

**The server decides.** ADE knows what it shows, not what else the server holds. It sends `stop_if_idle`, the `stop_if_alone` of `/quit` with one more condition: a stop loses nothing. The server refuses while it has a turn, a question, a queued prompt or message, a background terminal, subagent or workflow, a scheduled task, an active goal, a draft or a `/btw` thread, a page it serves, a worktree it entered, the output of a `!` command for the next prompt, a session it started, another client, or an approval given for the session. It also refuses when a resume would not be the same: a private session, a permission mode above the one in settings, another speed, trust for one run. Before it agrees it saves the model and effort. A server too old for the question answers with an error and keeps running, as does one that does not answer within two seconds.

**ADE asks only about its own.** The session is saved, on this computer, in no window and on the screen of no paired device, not the parent or child of one that works, and attached by this ADE with a command of no further arguments: a `--full-access` in it would come back over a mode picked since. A paired device counts with one session, the one it read last: with two pages open on one pairing, the session in the other page can go to sleep, and its next prompt starts it. Other session servers of the user are not asked. A managed session stays loaded (ADR 0004), and so does every session when `unload_idle_sessions_after_minutes` is 0.

**A prompt during the question waits for the answer**, on the lock that already keeps two prompts from starting two agents. Nothing else waits: ADE does not hold the connection while a server that hangs lets the two seconds pass. After a stop ADE also waits until the process is gone, or the next start would find it by its card.

**A plugin's status line is no activity.** A plugin that shows an account's limit changes it in every session while one is used, so an idle session would never have been idle for long enough. Only session servers send that line.

ADE keeps the session's records in its own memory, so a mention, a bot or a search still reads it. ADE's card lists it for `SendMessage`, which starts it. The server's own card is gone, as after any unload: `SendMessage` to the id of the CLI's session says that it is saved but not running.

**The history is not sent again when it is the same.** Sending it took seconds at 17 MB, and a phone that had just sent a message got its reply after it. With its consent the server gives the hash of the journal and the seq of its last line, and ADE keeps the hash only if it has that line. The next server hashes the journal it reads, and sends the lines since its start to a window that names the same hash. Anything that changed the journal meanwhile, a crash of ADE or an older server brings the whole history as before.

## Considered options

- Compare the messages that come again with the ones ADE has: a new server numbers them anew and some of its last events differ, so an equal message does not prove that nothing else changed.
- Leave a viewed session asleep until it is used: its model, mode and commands would be missing in the window, and the first reply would still wait for the history.
- ADE detaches and the server unloads by itself: no new message, but for 30 more minutes a turn that a message or a scheduled task starts would not show in ADE.
- Stop the process by its pid: ADE cannot know what the server holds.
- Drop the records as well: that frees about a quarter more memory, but a mention of the session would be empty until someone opens it.
