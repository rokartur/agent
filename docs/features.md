# Features

The long form of the README's feature list.

## In detail

- **Plugins in any language**: a plugin is a folder with `plugin.json` and a program that speaks JSON-RPC over stdin. It can add tools for the model, `/` commands and its own settings. `agent plugin install ./my-plugin` ([docs](../plugins/README.md)).
- **All your accounts, one agent**: add several Claude and ChatGPT accounts, Anthropic keys and OpenRouter keys. When one hits its limit, the agent moves to the next. `/usage` shows what is left.
- **One folder, nothing else**: settings, accounts, sessions, skills, plugins, MCP servers and prompts all live in `~/.agents`. A project can add its own `.agents` next to its code, with a `settings.json` for the model and approval rules its team shares; apart from its memory notes it loads, and its hooks run, only after you `/trust` the project. Copy the folder and your whole setup moves with it.
- **Edits that cannot go stale**: the agent edits by line anchors. If the file changed since it last read it, the edit is refused.
- **It checks its own work**: after each edit, your language server reports new errors and the checks in `.agents/edit-hooks.json` run. The agent fixes what they find.
- **Fewer tokens through headroom**: turn on `headroom` in `/settings` and model requests go through a `headroom proxy`. The agent installs and syncs a local one, or set `headroom_url` and `headroom_token` to use your own server.
- **Long loops stop resending history**: on Anthropic accounts, and on UsageFleet pools whose server supports it, Claude turns go in message threads (an Anthropic beta). The API keeps the conversation, so each turn sends only its new messages. Headroom or `ANTHROPIC_BASE_URL` turn it off for Anthropic accounts, and for both so does "Message threads" in `/settings`.
- **Long commands run async**: on Anthropic models that take async tools, a background Bash call answers "still running" at once and its exit arrives later as that same call's result. Meanwhile the model keeps working, answers your messages, or calls `wait` until the result comes. Other models get the exit as a message, as before.
- **Long pastes stay out of the way**: a paste of more than 3 lines shows as one tag, with its first lines in a box above the prompt. Paste it again or double-click the tag to put the full text in the prompt.
- **Rewind anything**: press Esc twice to go back to an earlier prompt. Your files go back with it.
- **Subagents**: it splits big work into parallel child agents. You tune how in a plain Markdown prompt, `.agents/swarm-prompt.md`.
- **Sessions that run sessions**: for work that takes many turns, a session starts whole sessions with `StartSession`, each in its own git worktree when it changes files, here or on another of your computers. Their answers come back to it as messages, it reviews and merges their branches, and you open any of them with `agent attach`. They run in auto mode, or in full access only when the session that started them has it, and only you approve what they ask for. They stay open while idle, so you can come back to one hours later, until you or that session stops it.
- **Many tool calls in one step** (experimental): turn on "Code mode" in `/settings` and the model can write a JavaScript script that makes its tool calls, uses one result in the next and returns only the part it needs to read. Each call in the script passes the same rules, hooks and prompts as a direct one; in auto mode the reviewer judges the whole script once. A script that waits on a long build can run in the background for up to 2 hours while you keep talking.
- **MCP and skills**: connect MCP servers, OAuth included. Drop in skills and see which ones you never use with `/skill-usage`.
- **Web built in**: search through Exa, Brave, Tavily or Perplexity. Fetch pages as Markdown. Give it a GitHub URL and it clones the repo to read.
- **It watches videos**: give it an mp4 or a YouTube link and it reads the title, description and chapters, sees a frame per scene, and reads what is said around each frame: the creator's subtitles, else a transcript made on your machine. Needs `ffmpeg`, `whisper-cpp`, the `/voice` model (`/voice settings` downloads others) and the Silero VAD model (the first transcript names the download); links also need `yt-dlp`, and the last 2 GB of downloads stay in `~/.agents/cache/videos`.
- **It reads PDFs**: `Read` returns a PDF's text, 20 pages at a time. Needs `pdftotext` from poppler.
- **It draws**: with a ChatGPT login, any session can ask for an image, a logo or an edit of a screenshot. The `ImageGenerate` tool writes it with `gpt-image-2` and shows the model the result. `image_model` in `~/.agents/settings.json` picks another one.
- **It shows pages**: when a report, chart, form or a choice between UI mocks reads better in a browser, the `Page` tool opens it there. When the call waits, a form or a mock pick answers back to the agent. Pages are served only to you and cannot load anything from the network.
- **It draws in the terminal**: for a quick look, a reply can hold a `ui` block of JSON that the terminal draws in place: stats, progress bars, stacked column and bar charts and Markdown, side by side or stacked.
- **You choose how much it does alone**: ask before every change, let a reviewer model approve, or `--yolo`.
- **Review you can measure**: `/code-review` reviews a change for the bugs it introduces, by the rules in your `REVIEW.md`. `/eval-builder` finds past changes that introduced a bug you later fixed, runs the review on each as it was merged, and shows the bugs it caught and the ones it missed; add a rule, run it again, and keep the rule only if the score moved. `/eval-builder reviewer` does the same for the auto-mode reviewer, on tool calls from your own sessions.
- **Every change in view**: `/git` opens a column right of the session with each repository in the folder and up to two levels below it, each of their worktrees, and the files changed in each against HEAD, by you or by the agent. Up and Down walk the files, Enter shows a diff with old and new line numbers, highlighted by language, that follows the selection, Enter on a repository folds it, `f` opens the repository's folder in the file manager or shows the file in it, Esc gives the keys back, `q` closes it. It needs a terminal 113 columns wide.
- **Sessions outlive the terminal**: close it mid-turn and the turn finishes anyway. `agent attach` picks the session up again in any terminal, and two terminals on one session see the same screen.

## Switch computers with /env

Run a session on another of your computers over Tailscale: its files, its shell, its accounts. No cloud relay, no pairing.

1. `agent service install` on the other computer, or `agent service install --on <computer_name>` from this one.
2. `/env <computer_name>` here. A new session starts there, in this terminal, and the session you leave keeps running.

`/env` alone lists your environments. `agent --on <computer_name>` starts a session there from the shell, and `agent --on auto` picks the least loaded computer. [Setup](remote-sessions.md).

## Scripts and CI

```sh
agent -p "Why is this test flaky?"       # print the answer and exit
agent --headless "Fix the lint"          # JSONL events
agent -p --tools Read,Grep "Map the API" # offer only these tools
agent acp                                # Agent Client Protocol for Zed and other editors
agent -p --trust "Fix the lint"          # load this project's .agents and run its edit hooks
```

A run waits up to 5 s for MCP servers; a slower one joins the run once it connects, and stderr says so. A server with a command whose tools Agent already knows starts at their first use, so the run does not wait for it. When `--tools` or the message names an MCP tool (`mcp__<server>__<tool>`), the run waits up to 120 s.

## Editors

`agent acp` speaks the Agent Client Protocol. In Zed's settings:

```json
"agent_servers": {"agent": {"type": "custom", "command": "agent", "args": ["acp"]}}
```

Each thread runs in its own process, in its own directory. The editor shows diffs, the task list and permission requests, offers skills and saved workflows after `/`, and picks the permission mode, model and effort per thread. Saved sessions open from its history with the mode, model and effort they last ran with. A new thread waits up to 5 s for MCP servers; a slower one joins later, and the editor says so. When the editor supports them, reads and edits of the project's files go through its buffers, Bash runs in its terminal, questions and plan approval come as forms, and a missing account opens `/login` in a terminal.

## Other providers

Any OpenAI- or Anthropic-compatible server works, local ones included:

```json
"custom_providers": [{"name": "ollama"}, {"name": "groq"}]
```

For a known name that needs a key, an API key saved in `/login` does the same without an entry (`ollama` and `lmstudio` take none there); save several and the next one takes over when one hits its limit. Their models show in `/model` as `<name>/<model id>`. A local Ollama at `127.0.0.1:11434` needs no entry: its pulled models show as `ollama/<model>` while it runs. For an unknown server, set `base_url` and, if it needs a key, `api_key_env`. For an Anthropic Messages endpoint, add `"api": "anthropic"`; for an OpenAI Responses one, `"api": "responses"`. `{"name": "openai"}` uses an OpenAI API key from `OPENAI_API_KEY`, `{"name": "meta"}` a Meta Model API key from `MODEL_API_KEY`.

<details>
<summary>Known names fill in the URL and the key variable</summary>

`ollama`, `lmstudio`, `groq`, `cerebras`, `mistral`, `xai`, `meta`, `deepseek`, `together`, `fireworks`, `deepinfra`, `novita`, `perplexity`, `huggingface`, `nvidia`, `baseten`, `nebius`, `scaleway`, `stackit`, `chutes`, `cortecs`, `fpt`, `firmware`, `302ai`, `conifer`, `celeris`, `orcarouter`, `vercel-ai-gateway`, `opencode`, `opencode-go`, `moonshotai`, `moonshotai-cn`, `kimi-coding`, `zai`, `zai-coding-cn`, `minimax`, `minimax-cn`, `alibaba-coding-plan`, `qwen-token-plan`, `xiaomi`, `ant-ling`.

</details>

## Installation options

Rerun the install command to fill in missing tools. Set `AGENT_INSTALL_DEPS` in the environment of the installer to choose what it installs.

- `all` (default) includes the core tools plus Poppler (`pdftotext`), FFmpeg (`ffmpeg` and `ffprobe`), yt-dlp and, except on macOS, ImageMagick for the model's own commands. On macOS and Linux it also checks for SSH and rsync. With Homebrew it installs whisper-cpp for transcription.
- `core` checks for Bun, ripgrep and fd. On macOS and Linux it also checks for Git, Bash and grep. On Windows these three are optional and the installer leaves them alone.
- `none` installs only the agent.

Both `core` and `all` try to install Blood on Apple Silicon and glibc Linux (arm64 and x86_64). Agent checks each archive against a pinned SHA-256 and runs the tool before enabling it. Set `AGENT_INSTALL_BLOOD=0` to skip this step. Intel Macs and musl Linux keep the regular tools. Windows uses ripgrep, fd and the usual shell commands.

The desktop app brings all of these: ripgrep, fd, jq and Blood's tools, on Windows too, so it needs no install command. Your own `rg`, `fd` or `jq` on PATH comes before the app's.

Agent looks in `.agent-blood` beside its executable for `bgrep`, `bfd`, `bdu`, `bjq` and `bawk`. In Agent shells these take the names `rg`, `fd`, `du`, `jq` and `awk`. On Windows that holds for `rg`, `fd` and `jq` in Git Bash, which keeps its own `du` and `awk`; PowerShell and cmd get the standard versions. The installer leaves system commands and shell profiles alone. Grep and Glob retry with ripgrep if bgrep cannot start or exits with code 2. Turn off **Blood tools** in `/config`, or **Settings → General → Blood command-line tools** in the app, to use the standard versions; the next command already does. `BLOOD_SHIM_OFF=1` in the environment does the same for one start.

On macOS and Linux the installer verifies the SHA-256 of Bun, ripgrep and fd before installing them alongside the agent. Add that directory to your PATH. Other packages use Homebrew, apt-get, dnf, pacman or apk and may require sudo on Linux. On Windows the installer uses winget or Chocolatey. Open a new terminal after installation. If a package fails, the installer warns and continues. Features that need that package remain unavailable until you install it.

## Choose a version

`agent update` installs the newest release of your update channel: `latest` has stable releases, `pre-release` also has betas and release candidates. Pick one under **Update channel** in `/config` or in the app under **Settings → About**; both use the same setting. The app has versions and releases of its own, so its number can differ from the CLI's. Until you pick, a beta or release candidate follows `pre-release` and a stable release follows `latest`. You can ask for something else:

```sh
agent update --check                       # say whether there is a newer release, change nothing
agent update --channel pre-release         # look in the other channel, this once
agent update 0.1.158 --allow-downgrade     # install an older release
```

An installed listener restarts so that it runs the new release. In a terminal, `agent update` asks first; `--yes` skips the question. Your sessions keep running either way.

An older release has to be able to read the sessions you already saved. If it cannot, or if it is from before this check existed, the downgrade is refused and nothing changes. The next start installs a newer release again, so set `auto_update` to `false` in `~/.agents/settings.json` to stay on an older one.

`--unattended` is for updates that nobody watches in a terminal, such as one started from the app or over SSH. It refuses to convert more than 32 GiB of sessions and names the command to run in a terminal on that computer.

## Windows

Windows 10 1803 or later: `install.ps1` puts `agent.exe` in `%LOCALAPPDATA%\Programs\agent` and adds that folder to your user `PATH`. Windows runs a tool such as `git.exe` from the agent's folder before `PATH`. Git for Windows is optional. The Bash tool, background tasks, hooks and `!` use Git Bash if present, then PowerShell 7, then Windows PowerShell 5.1. Set `"shell": "auto"` (default), `"bash"`, `"pwsh"`, `"powershell"` or `"cmd"` in your global `~/.agents/settings.json` and restart to change shells. The model sees the shell tool as `Bash`, `PowerShell` or `Cmd`, after the shell the session started with, and `--tools` takes that name too. Saved sessions, `PreToolUse` and `PostToolUse` hooks and plugins call it `Bash` in every shell, so a session continues under another shell or on another computer. Both PowerShell versions show `PS>`. Use PowerShell syntax in hooks and rules such as `PowerShell(Get-ChildItem*)` or `Cmd(dir*)` for cmd.exe. Bash deny and ask rules and hooks still apply to native shells. Bash allow rules only grant Bash commands. `agent service` is macOS and Linux only; run `agent serve --tailnet` instead, or `agent service install --on <host>` to set it up on a Mac or Linux host. `/voice` does not work on Windows yet. In Windows Terminal its own paste key (Ctrl+V) pastes text of any length and, from version 1.24.10921, an image; Alt+V pastes an image in any console. Other consoles report a paste as typed keys, so a line of it can send on its own; paste one line at a time there. A sign-in link opens in your browser. If no browser is running yet and the terminal runs the agent in a job object its children cannot leave, the browser the agent starts closes when the agent exits; open your browser first.
