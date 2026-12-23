# Dowód: nieinteraktywne CLI na testowym HOME

- Data: 2026-12-22 15:16 UTC
- Program: `/private/tmp/ade-prs-1222/cli/target/debug/agent` (sha256 `a8fd78a2bf0230f0…`)
- Rewizja: `44df77bfb7828c3e83edb6316b5f7b0cffe46d4d` + 2 zmienionych lub nieśledzonych ścieżek w drzewie roboczym
- HOME testowy: `/var/folders/v9/cn3kpgj53gg90zf8bdhj6n4h0000gn/T/parity-capture-rrhyb3d1/home-cli` (pusty na starcie, bez kont i poświadczeń); PATH=/usr/bin:/bin:/usr/sbin:/sbin
- Przechwycone przez `python3 ade/scripts/parity.py --capture`; kontrola porównuje sekcję `agent --help` z USAGE w `cli/src/main.rs`.
- Opis `update` w sekcji `agent --help` odnowiony 2026-12-23 z agent 0.1.159, sha256 `ec5e98b21e8b1e63…`, rewizja `e3f581ff`.

## agent --help

Kod wyjścia: 0

```text
agent v0.1.159
Fast, native coding agent for the terminal.

agent starts an interactive session by default. Use `agent -p <message>` to run one noninteractive request.

Usage:
  agent [flags] [message...]
  agent <command> [...args]

Commands:
  attach [id]                 Return to a running session, or open a saved one; lists the running ones without an id
  connect --on host ...       Relay stdin and stdout to a session server on another computer, for ADE's window
  connect --sessions [--on host]  List this computer's or the selected host's running and saved sessions as JSON
  connect --workspace-write grant|revoke --session id --server pid
                              Grant or revoke filesystem:write here for the entire running session and current project
  serve --tailnet             Accept sessions from your other computers over Tailscale; needs "serve_tailnet": true,
                              which service install sets
  service install [--on host] Run serve --tailnet now and after every login, here or over ssh on host.
                              Set listener variables in ~/.agents/service.env, one KEY=VALUE per line.
                              Use service status, restart or uninstall to manage the listener.
  service protect [--undo] [--yes]
                              Protect the listener's manager from memory pressure on Linux with systemd.
                              --undo removes the protection. --yes confirms every proposed change.
  plugin install <name|path>  Copy a bundled plugin or a plugin directory into ~/.agents/plugins
  plugin update [name...]     Copy installed plugins again from their directories, or update bundled ones; all
                              when no name is given
  plugin remove <name>        Remove an installed plugin
  plugin list                 List bundled and installed plugins
  update [version]            Check for a newer release now and install it, or install that exact version.
                              --channel latest|pre-release looks there this once, --allow-downgrade lets it be older
                              than this one, --yes restarts the listener without asking. --unattended is --yes for
                              a script on another computer: it refuses to convert very large saved sessions.
                              --check only says whether there is a newer one
  doctor [--provider <p>]     Ping every saved account and show its limits; exits 1 if one fails
  eval-reviewer <cases.jsonl> Ask the auto-mode reviewer about saved tool calls and count the answers that match;
                              --runs <n> reviews per case (3), --model <id> another model; /eval-builder reviewer
                              writes the cases
  acp                         Serve the Agent Client Protocol on stdin and stdout, for editors like Zed
  acp --login                 Open /login, for an editor's terminal login
  hook <agent> <event>        Tell the ADE terminal this agent runs in whether it works or waits; for agent hooks
  status <text>               Show a short status on the ADE sidebar row of the session in this folder

Flags:
  --model <id>                Model id, e.g. claude-opus-5-5
  --thinking, --effort <level> off, minimal, low, medium, high, xhigh, max
  -p, --print                 Run the message, print the answer and exit
  --json                      Non-interactive: suppress streamed text and print one JSON summary
  --headless                  Run the message, print JSONL events (tool, session, usage, done, error)
  -c, --continue              Continue the latest session in this directory
  -r, --resume [id]           Open a session by id or id prefix, or pick one from the list
  --on <environment>          Run the session on one of your computers, local, or auto for the least loaded one
  --add-dir <path>            Also work in this directory; repeat for more, /workspace changes the list
  --no-session                Do not save the session
  --auto                      Let a reviewer model approve tool calls
  --full-access, --yolo       Run every tool call without asking
  --ask                       Ask before commands, file edits, URL fetches, subagents, MCP and plugin tools
  --accept-edits              Run edits in the workspace, ask before everything else
  --parent <id>               Run as a subagent of that session: linked to it, no Agent, Task*, web, AskUserQuestion, plan or worktree tools;
                              with --headless, stdin takes the task and later messages as JSON string lines
  --explore                   With --parent: only read and rg, no modes prompt
  --web                       With --parent: keep WebSearch, WebFetch and GetSearchContent
  --script                    With --headless --parent: the task is a Code script, run with no model
  --trust                     Trust this project for this run: load project settings, skills and prompts and run edit hooks
  --tools <a,b,...>           With acp, -p, --json or --headless: offer only these tools
  --account <p>=<name>        Use that saved account first for provider p, like a pin in /account
  -h, --help                  Display this help and exit
  --version                   Print the agent version and exit

Examples:
  agent
      Start a fresh interactive session

  agent -p "Explain the changes in this repository"
      Run one request, print the answer and exit

  agent -c
      Continue the latest session in this directory

  agent plugin list
      Show bundled and installed plugins

Run `/help` inside an interactive session for slash commands.

Learn more about agent:  https://agent.rokartur.com
Report a problem:        https://github.com/rokartur/agent/issues
```

## agent --version

Kod wyjścia: 0

stdout:

```text
agent 0.1.159
```

## agent --bogus

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
Unknown option --bogus.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent --headless --print hi

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--headless cannot be combined with --print.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent --no-session -c

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--no-session cannot be combined with --resume or -c.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent -r -p

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--resume without an id opens the session list, so it needs the interactive mode.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent --tools Read hi

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--tools needs acp, -p, --json or --headless; /settings would reset the tool list.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent --script --headless

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--script needs --headless and --parent.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent --thinking huge

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--thinking takes one of: off, minimal, low, medium, high, xhigh, max.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent --account anthropic

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--account needs provider=name.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent --on studio -p hi

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
--on starts an interactive session, so it takes no acp, -p, --json, --headless or --parent.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent acp -p

Kod wyjścia: 2

stdout:

```text

```

stderr:

```text
acp opens the editor's sessions, so it takes no message, -p, --json, --headless, -c or -r.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent -p hi

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: No provider listed any model.
```

## agent --json hi

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: No provider listed any model.
```

## agent --headless hi

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: No provider listed any model.
```

## agent --headless

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: No provider listed any model.
```

## agent doctor

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: No saved account. Use /login.
```

## agent doctor --provider nope

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Usage: agent doctor [--provider anthropic|openai-codex|openrouter|github-copilot|xai-grok|usagefleet].
```

## agent plugin list

Kod wyjścia: 0

stdout:

```text
usagefleet       0.7.0      available  usagefleet limits in the footer; refuses prompts while the group budget is blocked
```

## agent plugin frob

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Unknown plugin command.
[pełny tekst pomocy, jak w sekcji agent --help]
```

## agent update

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Only release builds update themselves. Rebuild from source instead.
```

## agent attach

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: agent attach needs a terminal.
```

## agent status

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Usage: agent status <text>
```

## agent message

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Usage: agent message <session> <text>
```

## agent crew

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Usage: agent crew <coordinator> task <name> [--after <name>]... <prompt>
       agent crew <coordinator> gate <question>
```

## agent hook claude Stop

Kod wyjścia: 0

stdout:

```text

```

## agent eval-reviewer

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Usage: agent eval-reviewer <cases.jsonl> [--runs <n>] [--model <id>]
```

## agent connect

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Usage: agent connect --hosts, agent connect --sessions [--on <host>], agent connect --stop <id> --server <pid> [--on <host>], agent connect --workspace-write grant|revoke --session <id> --server <pid>, or agent connect --on <host> (--server <pid> | --session <id> [--cwd <dir>] | --cwd <dir> | --private-cwd <dir>).
```

## agent serve --tailnet

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: agent serve --tailnet runs only with "serve_tailnet": true in ~/.agents/settings.json.
```

## agent service frob

Kod wyjścia: 1

stdout:

```text

```

stderr:

```text
error: Usage: agent service install [--on <host>]|status|restart|uninstall|protect [--undo] [--yes].
```

## Pliki utworzone w HOME

```text
.agents
.agents/cache
.agents/cache/models.json
.agents/modes
.agents/modes/ponytail.md
.agents/sessions
.agents/sessions/3500e1e5.jsonl
.agents/sessions/3959eabf.jsonl
.agents/sessions/b42db3f2.jsonl
.agents/sessions/b4f8a1fd.jsonl
```
