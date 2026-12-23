# Remote sessions

A session can run on another of your computers on the same [Tailscale](https://tailscale.com) tailnet. The session uses that computer's files, shell, settings, accounts, MCP servers, plugins and skills. Your terminal only shows it. The connection is plain TCP inside the tailnet: WireGuard encrypts it and Tailscale tells the host who connects. There is no cloud relay and no pairing code. See [ADR 0002](adr/0002-remote-sessions-over-tailscale-only.md).

The examples call the host `studio`. Use its Tailscale name, as `tailscale status` shows it.

## On the host

1. Install agent and log in to your providers there. A remote session uses the host's accounts, not the ones on your laptop.
2. Start the listener, now and after every login:

   ```sh
   agent service install
   ```

   This turns on `"serve_tailnet": true` in the host's `~/.agents/settings.json`. The listener listens only on the host's Tailscale addresses, never on `0.0.0.0`, on port 24368 (`tailnet_port` changes it). It accepts a device only when `tailscale whois` reports your own login for it. Tagged devices and devices of other users of a shared tailnet are refused. A computer without `"serve_tailnet": true` opens no network port.

   From the computer you type on, `agent service install --on <host>` does steps 1 and 2 over one `ssh <host>`: it installs agent there when it is not found, then runs `agent service install` in the host's login shell. `<host>` is any name `ssh` accepts, such as an alias from `~/.ssh/config`; with Tailscale SSH no keys are needed. Log in to your providers on the host afterwards.

On macOS this loads a launchd agent, `~/Library/LaunchAgents/com.rokartur.agent.tailnet.plist`, which logs to `~/.agents/tailnet.log`; the listener empties that log when it starts and finds it over 1 MB. It starts when you log in, so a Mac without a screen needs automatic login (System Settings > Users & Groups). Also turn off VPN On Demand in the Tailscale app's settings there: with it on, Tailscale can stay "Not Connected" after a restart and its menu cannot turn it on. On Linux it enables a systemd user unit, `~/.config/systemd/user/agent-tailnet.service`, and turns on lingering, so it starts at boot without a login; its log is in `journalctl --user -u agent-tailnet.service`. Either way it starts the listener again when it exits, for example while Tailscale is not up yet.

Sessions get the listener's environment, and `install` gives it the `PATH` of the shell you run it in, so run it where your tools (git, rg, compilers) are found. Run `agent service install` again after you move agent or change `PATH`. With the macOS firewall on, allow incoming connections for `agent` when macOS asks.

- `agent service status` says whether the listener runs and where its log is.
- `agent service restart` starts it again. An update of agent does this itself, so the listener runs the new release. Remote terminals connect through the listener, so each one reconnects once; their sessions keep running.
- `agent service uninstall` stops it and removes it from startup. Sessions that run keep running; `agent attach` on the host reaches them.

To run the listener without the service, for example to watch its output, run `agent service uninstall` first, then `agent serve --tailnet` in a terminal; two listeners cannot share the port.

### Configure the listener

Put one literal `KEY=VALUE` per line in `~/.agents/service.env` and run `agent service restart`. The service reads the file without expanding shell expressions. Quote a value that holds a space followed by `#`, which starts a comment, or that begins with a quote. Single quotes keep the text as written: `PASSWORD='abc #1'`. Double quotes accept `\n`, `\"` and `\\`. It ignores changes to `HOME`, `PATH` and `AGENT_SERVICE_UNIT`. Run `agent service status` to see which names it accepted and which lines it skipped. A listener you start in a terminal uses your shell environment.

On Linux, an absolute `XDG_CONFIG_HOME` moves the user unit to `$XDG_CONFIG_HOME/systemd/user/agent-tailnet.service`. Otherwise it lives under `~/.config/systemd/user`. If status reports `linger-disabled`, the service may stop at logout. Follow the advice shown by `status` and check again.

### Keep the host reachable under memory pressure

On Linux with systemd, run `agent service protect` after installing the service. It asks whether to include loaded SSH and Tailscale services and shows the files it would write. Review the plan before confirming. The system files require sudo. The `--yes` option accepts both prompts, including remote access protection.

Run `agent service protect --undo` to remove those settings. Shared settings stay in place while another user needs them. If a file differs from the generated version, the command stops before changing the plan. Review the named file and preserve any local edits before retrying. Uninstalling the listener leaves memory protection in place.

### Editing files from another computer

The desktop file viewer opens remote files read-only by default. To allow edits, use a terminal **on the host**, in the trusted project directory of an active, saved session. Run `agent connect --sessions` and check the full session id, server pid and directory. Replace the example values below with that session's identifiers.

```sh
agent connect --workspace-write grant --session a12b34cd --server 12345
```

This grants `filesystem:write` to **all eligible desktop windows of this session** in this process and project. Only grant it while you trust every computer on your account. Reopen the file after granting access. The editor can replace existing, permitted UTF-8 files up to 1 MiB. It asks before loading more than 256 KiB. Private files, links, files that look like credentials, denied edits, edits that require a tool prompt or hook, private sessions, planning and managed sessions stay read-only. The credential check goes by the file name and recognizable text, so it can miss a plain password in an ordinary file. These controls do not grant any access to a paired web client or external MCP application.

To withdraw access, run this command on the same host with the same identifiers.

```sh
agent connect --workspace-write revoke --session a12b34cd --server 12345
```

The next save checks the host's decision again. A switch of directory or conversation, a server restart or a closed session also ends the grant. If the file changed on the host, keep a copy of your draft and reload the file before merging your edits. Older hosts support no remote saves. Update the CLI there and restart the session to enable the option.

## On the computer you type on

Your other computers online on the tailnet show up as environments by their Tailscale name: untagged macOS, Linux and Windows devices logged in as you, as `tailscale status` lists them. To keep a host offered while it is offline, so `agent attach` shows the sessions it last had, list it in `~/.agents/settings.json`:

```json
{ "environments": ["studio"] }
```

Then:

- `agent --on studio` starts a session on `studio`. Flags and a message work as they do locally: `agent --on studio -c`, `agent --on studio fix the failing test`. A piped message does not reach a remote session.
- `agent --on auto` starts the session on the least loaded of your computers that has the same directory, this one included: the lowest 1-minute load average per CPU, this computer on a tie. The session says where it started and why. A computer that does not answer within 5 s is left out.
- `"default_environment": "studio"` makes `agent` start every session there, and `"auto"` places each one as `--on auto` does. `agent --on local` still starts one here.
- `/env` opens the environments: Enter on one starts a new session there, and in a local session you add one to `environments` or remove a saved one with `d`. `/env studio` starts a new session on `studio` in this terminal, and the session you leave keeps running.
- `agent attach` lists the running sessions of every environment, tagged with the computer. A computer in `environments` that does not answer shows the sessions it had when it last answered, greyed out; a discovered one that does not answer is left out. `agent attach <id>` finds the session on any of them.

Sessions on different computers can message each other. `ListAgents` lists the running sessions of your other computers as `<computer>:<session>`, and `SendMessage` to that address starts a turn in the session there. That session sees the sender's address in the same form and can reply to it, but the reply arrives only when the sender's computer runs the listener too (`agent service install`). `notify_when_idle` works only for sessions on the same computer.

A session can also hand a task to another computer: the `Agent` tool takes `on: "studio"` (or `"auto"`), and the subagent runs there, on that computer's files, tools and accounts, in the same directory path. When that path is missing there and is a git project, it is first copied over with rsync like the copy a new remote session offers, and the subagent's changes stay on that copy; any other missing path leaves the subagent in the host's home. From Windows nothing is copied: the subagent starts in the host's home when the path is missing there. Only its text answer comes back; images it looked at, such as `Video` frames, stay there. Stopping the subagent closes the connection, and the host then stops its process. The host needs a release that has remote subagents.

A session can start a whole session on another computer too: `StartSession` takes the same `on`. That managed session runs there with no terminal, in `auto` permission mode or in `full access` when the session that started it has it, and each of its answers comes back as a message. `delegate_task` starts one the same way, but in the mode of the session that calls it, which the new session cannot raise. For the answers to come back, the computer that started it must have `serve_tailnet` on and its listener running (`agent service install` does both); with the setting off `StartSession` refuses. `worktree` puts the session in a new git worktree on the host, and its branch comes back with `git fetch <computer>:<path> worktree-<name>:worktree-<name>`, which needs ssh to that computer. `agent attach <id>` opens the session from any of your computers, and that is where you approve what it asks for: the session that started it cannot. In the desktop window, `/tasks` in the session that started it lists it as `<computer>:<id>`, to open or to stop, and the opened conversation joins its starter's group in the sidebar when thread groups are on. `TaskStop` stops it, and only the session that started it can. The path must be inside a git project, on the host too; a project missing there is copied over whole, except a linked worktree, whose repository stays in its main checkout, and a session never falls back to the host's home. See [ADR 0004](adr/0004-a-session-manages-other-sessions-with-one-tool.md).

A session started from another computer knows it: its prompt names the computer your terminal is on, so the model does not take the host's screen, apps or files for yours. `AGENT_USER_DEVICE` carries that name to its subagents and shell commands.

A new remote session starts in the same directory path as your terminal. When that directory does not exist on the host, it starts in the host's home directory and says so. From Windows it never offers to copy the project with rsync: a `C:\` path names no directory on another computer, and Git for Windows ships no rsync. Move it with `!cd <dir>`, then use `/worktree` to pick a branch or a worktree there.

The project is the host's: `@` file completion, `!` commands, git status and diffs all come from the host. What you do on your own computer stays there: Ctrl+V (or your terminal's own paste key, such as Cmd+V, when it sends an empty paste) pastes an image from your clipboard, a file you drag into the terminal is read from your disk, and `/copy`, copied selections and links you click use your clipboard and your browser.

When the connection drops (Wi-Fi off, a network change, sleep), the session keeps running on the host, and a permission prompt waits there. Your terminal keeps the session on screen, says it is reconnecting, and tries again every few seconds. Once the host answers, the screen shows everything the session did meanwhile and takes keys again. Keys typed while it reconnects are not sent. Ctrl+C stops trying and leaves; `agent attach` returns to the session later.

Several computers can attach to one session at once, as terminals on one computer can. `/model` lists the host's models. To change the host's settings or log in to a provider there, do it on the host.

The two computers update separately, or together from the Agent window: **Settings → Environments → Manage → Update agent…** updates one of them over SSH, and **Settings → About → Update everything…** all of them. When their releases cannot talk to each other, the client names the computer to update and the version.
