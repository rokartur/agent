# Dowód: /help i /hotkeys w prawdziwym TUI na testowym HOME

- Data: 2026-12-23 11:29 UTC
- Program: `/Volumes/Kingston/offload.noindex/developer/agent/.agents/worktrees/ade-int/cli/target/debug/agent` (sha256 `d171856a8a4dcdb2…`)
- Rewizja niedostępna w kopii bez metadanych Git.
- HOME testowy: `/var/folders/mn/xzbdlcgd5y98plnlr81z4hy40000gn/T/parity-capture-0305799j/home-tui` (pusty na starcie, bez kont i poświadczeń); PATH=/usr/bin:/bin:/usr/sbin:/sbin
- Terminal: tmux 200×150, `TERM=xterm-256color`, macOS (etykiety skrótów w wariancie macOS)
- Kroki: start `agent` → `/help` → `/clear` → `/hotkeys` → `/quit`
- Procesy z tym HOME po `/quit`: 0

## Ekran startowy

```text
 ⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⣄   agent v0.1.159                                                                                                                                       ╭────────────────────────────────╮
 ⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡷  loading models                                                                                                                                       │ /pri/var/fol/mn/xzb/T/par/work │
 ⣿⣿⣿⣿⣿⣿⣿⣿⣿⡿⠋   /pri/var/fol/mn/xzb/T/par/work                                                                                                                       │ loading models                 │
                                                                                                                                                                    │ ● high                         │
ℹ skills: 0 loaded                                                                                                                                                  │ ctx 0%                         │
ℹ ponytail: loaded, level full                                                                                                                                      │ permission: ask                │
✗ error: No provider listed any model.                                                                                                                              ╰────────────────────────────────╯
❯ Ask, /command, @file
  ? for shortcuts
```

## /help

```text
ℹ help: 88 commands
  /help           Show available slash commands
  /clear          Start a fresh conversation
  /new            Alias of /clear
  /resume         Resume a saved session
  /rename-title   Rename the current session
  /rename         Alias of /rename-title
  /rewind         Go back to an earlier prompt: restore code, conversation or both, or summarize from there
  /rename-title-ai Name the session again from its first prompt
  /clone          Duplicate the current session at the current position
  /branch         Alias of /clone: continue in a copy, the original stays as it was
  /import         <file.jsonl>: Resume a session agent's /export wrote; not Claude Code logs, text or settings
  /export         [path]: Write this session to a new file: .jsonl for /import (default), .md for plain text
  /workspace      [add <path> | remove <path> | list]: Extra directories this session also works in
  /add-dir        <path>: Alias of /workspace add <path>
  /cd             <path>: Move this session to another directory, keeping the conversation
  /pwd            Show the working directory
  /model          [search]: Select model
  /settings       Open settings menu
  /config         Search and change settings, or set one: /config theme=light
  /theme          Pick colors for a dark or light terminal, or a color-blind or 16-color one, and the code highlighting theme
  /permissions    [mode]: Pick the mode, and list, add and delete allow, ask and deny rules and this session's grants
  /approvals      Alias of /permissions
  /auto-review    List calls the auto-mode reviewer denied; <n> allows one once, <n> session for the session
  /thinking       [level]: Pick or set reasoning effort
  /effort         [level]: Pick or set reasoning effort
  /init           Explore the repo and create or update AGENTS.md; ~/.agents/prompts/init.md overrides the prompt
  /memory         Review instruction sources and imports, manage memory and notes
  /code-mode      Turn Code mode on or off: the model writes one script for many tool calls
  /fast           Step speed, or on (fast), off (standard), ultrafast; quicker output, billed higher, on models that offer it
  /ponytail       <off | lite | full | ultra>: Set the ponytail level
  /caveman        <off | full | ultra | wenyan>: Set the caveman level
  /voice          [settings]: Dictate in any language with whisper.cpp, Enter to stop; settings picks the model and language
  /context        Show what fills the context window and how well it caches
  /context-window <100k to 1M | auto>: Set this model's context window
  /copy           [n]: Copy the last agent message, or the nth latest, to clipboard
  /copy-session-path Copy this session's file path to clipboard for another session to read
  /session        Show the session id, file and context use
  /status         Show version, session, model, account, permissions, MCP servers and context
  /hotkeys        Show all keyboard shortcuts
  /raw            Toggle raw mode (disable mouse capture for native terminal selection)
  /vim            Toggle Vim editing mode for the composer
  /statusline     [toggle <item> | command <cmd> | reset]: Configure status corner items or custom status line command
  /hooks          List configured lifecycle hooks (PreToolUse, PostToolUse, UserPromptSubmit, Stop, ...) and before_tool rules
  /sandbox        [off | workspace-write | read-only | network on|off]: Configure OS sandbox for shell commands
  /keybindings    Open ~/.agents/keybindings.json in your editor and reload on save
  /terminal-setup [apply]: Check or install Shift+Enter newline and Option-as-Meta setup for this terminal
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
  /mcp            Manage MCP servers or import from Claude Code and Codex with /mcp import global|project
  /usage          Show token usage, cost and subscription limits
  /cost           Alias of /usage
  /stats          Show sessions and tokens over time
  /release-notes  Link the release notes of this version
  /history        Search previous prompts
  /changes        List files changed in this session and show their diffs
  /git            Show a sidebar of every repository and worktree here and their uncommitted changes
  /diff           Alias of /git: uncommitted changes, untracked files included
  /skill-usage    Show how often each skill was used, least used first
  /rtk            Show rtk token savings
  /tasks          Show background shells, subagent runs and scheduled tasks
  /agents         [new <name> | edit <name>]: List custom Markdown subagents (.agents/agents, .claude/agents), create or edit one
  /ps             Alias of /tasks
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
    !                           shell mode (run a bash command)
    /                           commands and skills menu
    @                           file path completion
    /btw                        ask a side question without saving to the session
    Enter                       send; while working, steers the turn or queues it per Messages while working
    Option+Enter                while working, send the other way; otherwise a new line
    Ctrl+Enter, Ctrl+X Ctrl+S   while working, send the draft and everything waiting now
    Shift+Enter, Ctrl+J         new line
    Tab                         complete a /command, /skill, @path, or accept ghost suggestion
    Up, Down                    prompt history and menu selection
    Ctrl+P, Ctrl+N              previous / next history entry
    Ctrl+R                      search previous prompts
    Option+Up                   edit queued and steering messages
  Edit & Clipboard
    Cmd+Z, Ctrl+_               undo the last edit
    Ctrl+A E U K W              line editing (kills push to kill ring)
    Ctrl+Y, Option+Y            yank killed text, cycle kill ring
    Option+D, Ctrl+Delete       delete word forward
    Ctrl+G, Ctrl+X Ctrl+E       open the prompt in $VISUAL / $EDITOR
    Ctrl+S                      stash or restore the current draft
    Ctrl+V                      paste image from clipboard
    Cmd+C                       copy selected text
    Ctrl+C                      clear the editor
  View & Modes
    ?                           toggle inline shortcuts sheet (empty editor)
    Ctrl+O                      expand or collapse tool output and thinking
    Ctrl+L                      redraw the screen
    Shift+Tab                   cycle ask, accept edits, plan and auto (also Alt+M)
    Option+T                    cycle thinking / effort level
    Option+P                    open the model picker
    Option+Shift+P              cycle models pinned with Tab in /model
    Option+O                    step speed, as /fast
    PageUp, PageDown            scroll the transcript
    Option+Down                 jump to the latest message
    Down                        walk shells, agents, sessions and workflows below the prompt (empty editor)
    Cmd+Shift+B                 switch branch or move session to another worktree
  Panels
    /effort                     Left/Right adjust · s session only · Tab toggle Ultracode
    /model                      Tab pin · Left/Right adjust effort
    /config                     Up/Down across tabs, search and settings · Left/Right tabs
    /git                        Enter open diff · Left/Right fold checkout · q close sidebar
    /voice                      Enter stop and transcribe · Esc or Ctrl+C cancel
    Ctrl+X O / Y                inspect or approve last auto-mode denial
  Stop
    Esc                         close shortcuts / panel, or abort the running turn (before any answer, retracts the prompt)
    Ctrl+B                      move a running foreground command or subagent to the background
    Esc Esc                     rewind to an earlier prompt, its files or both (idle)
    Ctrl+Z                      suspend to the shell (fg resumes; the session server keeps running)
    Ctrl+C Ctrl+C               quit
    Ctrl+D                      quit on an empty editor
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
.agents/peers/75328.json
.agents/peers/75328.sock
.agents/serve
.agents/sessions
.agents/sessions/c277be30.jsonl
.agents/sessions/fa721108.jsonl
```
