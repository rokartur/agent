# Dowód: /help i /hotkeys w prawdziwym TUI na testowym HOME

- Data: 2026-12-20 20:20 UTC
- Program: `/private/tmp/ade-t3-6517.S7fUck/agent-cli/src/cli/target/debug/agent` (0.1.142, SHA-256 `5ed86f8ee95ba591dd994293233c76173e75b6a15e4e6aa1ec12bf991bd6f0df`)
- Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Kopia na Studio bez katalogu Git. SHA-256 spisu 201 plików CLI `f8745a60860540c99ac6585f96c539c9a6254a59ee8a927b7e2442844a1b38d1` według `cli-contracts.md`.
- HOME testowy: `/tmp/ade-t3-6517.S7fUck/agent-cli/capture38/home-tui` (pusty na starcie, bez kont i poświadczeń); PATH=/usr/bin:/bin:/usr/sbin:/sbin
- Terminal: tmux 200×150, `TERM=xterm-256color`, macOS (etykiety skrótów w wariancie macOS)
- Kroki: start `agent` → `/help` → `/clear` → `/hotkeys` → `/quit`
- Procesy z tym HOME po `/quit`: 0

## Ekran startowy

```text
 ⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⣄   agent v0.1.142                                                                                                                                            ╭───────────────────────────╮
 ⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡷  loading models                                                                                                                                            │ /pri/tmp/ade/age/cap/work │
 ⣿⣿⣿⣿⣿⣿⣿⣿⣿⡿⠋   /pri/tmp/ade/age/cap/work                                                                                                                                 │ loading models            │
                                                                                                                                                                         │ ● high                    │
ℹ skills: 0 loaded                                                                                                                                                       │ ctx 0%                    │
ℹ ponytail: loaded, level full                                                                                                                                           │ permission: ask           │
✗ error: No provider listed any model.                                                                                                                                   ╰───────────────────────────╯
❯ Ask, /command, @file
  ? for shortcuts
```

## /help

```text
ℹ help: 64 commands
  /help           Show available slash commands
  /clear          Start a fresh conversation
  /resume         Resume a saved session
  /rename-title   Rename the current session
  /rename-title-ai Name the session again from its first prompt
  /clone          Duplicate the current session at the current position
  /import         <file.jsonl>: Import and resume a session from a JSONL file
  /export         [path]: Export session: .jsonl (default) or .md for plain text
  /workspace      [add <path> | remove <path> | list]: Extra directories this session also works in
  /model          [search]: Select model
  /settings       Open settings menu
  /config         Search and change settings
  /theme          Pick colors for a dark or light terminal, or a color-blind or 16-color one, and the code highlighting theme
  /permissions    <mode>: ask, accept edits, auto or full access
  /thinking       [level]: Pick or set reasoning effort
  /effort         [level]: Pick or set reasoning effort
  /memory         Review instruction sources and imports, manage memory and notes
  /code-mode      Turn Code mode on or off: the model writes one script for many tool calls
  /fast           Step speed: standard, fast, ultrafast; quicker output, billed higher, on models that offer it
  /ponytail       <off | lite | full | ultra>: Set the ponytail level
  /caveman        <off | full | ultra | wenyan>: Set the caveman level
  /voice          [settings]: Dictate in any language with whisper.cpp, Enter to stop; settings picks the model and language
  /context        Show what fills the context window and how well it caches
  /context-window <100k to 1M | auto>: Set this model's context window
  /copy           Copy last agent message to clipboard
  /copy-session-path Copy this session's file path to clipboard for another session to read
  /session        Show the session id, file and context use
  /hotkeys        Show all keyboard shortcuts
  /compact        [note]: Summarize older messages
  /handoff        [next task]: Summarize this conversation and continue in a fresh session
  /plan           [task | export [file] | implement | exit]: Plan mode, read-only until you pick what to do with the plan; ~/.agents/prompts/plan.md overrides the prompt
  /code-review    [ref | a..b | PR number]: Review a change for the bugs it introduces, by the rules in REVIEW.md; ~/.agents/prompts/code-review.md overrides the prompt
  /eval-builder   [reviewer]: Test /code-review on past changes that introduced a bug, then tune REVIEW.md; reviewer tests the auto-mode reviewer on saved tool calls;
                  ~/.agents/prompts/eval-builder.md and eval-reviewer.md override the prompts
  /todos          Show and edit the todo list
  /plugins        Install, enable and disable plugins
  /skills         Enable and disable skills
  /trust          Load this project's settings, skills and prompts and run its edit hooks
  /untrust        Stop loading this project's settings, skills and prompts and running its edit hooks
  /reload         Install a newer release if there is one and restart this session in place: skills, settings, plugins, MCP servers, AGENTS.md and CLAUDE.md load again
  /reload-skills  Read skills and prompts from disk again, without restarting the session
  /mcp            Check MCP configuration and status, reconnect, log in or enable servers
  /usage          Show token usage, cost and subscription limits
  /history        Search previous prompts
  /changes        List files changed in this session and show their diffs
  /git            Show a sidebar of every repository and worktree here and their uncommitted changes
  /skill-usage    Show how often each skill was used, least used first
  /rtk            Show rtk token savings
  /tasks          Show background shells, subagent runs and scheduled tasks
  /workflows      Show workflow runs: progress, pause, stop, save as a command
  /goal           [objective | pause | resume | stop | done]: Set a goal the agent keeps working toward, or manage it
  /btw            <question>: Ask a side question without touching the session
  /worktree       [name]: Move this session to a git worktree or remove one: pick one, or name a branch to open or create
  /login          Add a Claude or ChatGPT account or an API key
  /logout         Remove a saved account
  /account        Show accounts and their usage; pick one to use until it reaches the switch threshold
  /detach         Close this terminal's view and leave the session running; `agent attach` returns to it
  /attach         Show the running sessions: switch this terminal to one, or stop it
  /back           Switch this terminal to the session that started this one with StartSession
  /move           <name>: Move this thread with its branch, commits and uncommitted changes to another computer and go on there
  /env            [name]: Pick, add or remove the computers sessions can run on, or start a new session on one; this one keeps running
  /quit           Quit agent
  /skill:<name>   run a skill (0 loaded)
  /prompt:<name>  run a prompt (0 loaded)
  /profile:<name> turn a skill profile on or off (0 defined)
```

## /hotkeys

```text
ℹ hotkeys
  Send & Prompts
    !                            shell mode (run a bash command)
    /                            commands and skills menu
    @                            file path completion
    /btw                         ask a side question without saving to the session
    Enter                        send; while working, steers the turn or queues it per Messages while working
    Option+Enter                 while working, send the other way; otherwise a new line
    Shift+Enter, Ctrl+J          new line
    Tab                          complete a /command, /skill, or @path
    Up, Down                     prompt history and menu selection
    Ctrl+R                       search previous prompts
    Option+Up                    edit queued and steering messages
    Ctrl+V                       paste an image from the clipboard
  Edit & Clipboard
    Cmd+Z, Ctrl+Z                undo the last edit
    Cmd+Left/Right, Ctrl+A/E     jump to line start / end
    Option+Left/Right, Opt+B/F   move by word
    Ctrl+W, Option+Backspace     delete word backward
    Ctrl+U, Cmd+Backspace        delete to line start
    Ctrl+K                       delete to line end
    Cmd+C                        copy selected text
    Ctrl+C                       clear the editor
  View & Modes
    ?                            toggle inline shortcuts sheet (empty editor)
    Ctrl+O                       expand or collapse tool output and thinking
    Ctrl+L                       redraw the screen
    Shift+Tab                    cycle effort / thinking level
    Ctrl+P                       cycle models pinned with Tab in /model
    PageUp, PageDown             scroll the transcript
    Option+Down                  jump to the latest message
    Down                         focus shells, agents, sessions and workflows below the prompt (empty editor)
    Cmd+Shift+B                  switch branch or move session to another worktree
  Panels
    /effort                      Left/Right adjust · s session only · Tab toggle Ultracode
    /model                       Tab pin for Ctrl+P · Left/Right adjust effort
    /config                      Up/Down across tabs, search and settings · Left/Right tabs
    /git                         Enter open diff · Left/Right fold checkout · q close sidebar
    /voice                       Enter stop and transcribe · Esc or Ctrl+C cancel
  Stop
    Esc                          close shortcuts / panel, or abort the running turn (before any answer, retracts the prompt)
    Esc Esc                      rewind to an earlier prompt and its files (idle)
    Ctrl+C Ctrl+C                quit
    Ctrl+D                       quit on an empty editor
```

## Pliki w HOME po /quit

```text
.agents
.agents/cache
.agents/cache/models.json
.agents/history.jsonl
.agents/modes
.agents/modes/ponytail.md
.agents/peers
.agents/peers/15480.json
.agents/peers/15480.sock
.agents/serve
.agents/sessions
.agents/sessions/1c331173.jsonl
.agents/sessions/5f5fe181.jsonl
```
