# Working in the Agent window

## Continue a CLI session

Open the command palette with Cmd+K on macOS or Ctrl+K on Windows and Linux. Choose **Open Agent CLI session**, then select the project and conversation. For a live session, the CLI and the window show the same turn. Answer a question in either place. When the answer reaches the other client, its form closes.

Search by name, session ID, folder, or state (`running` or `saved`). Combine terms to narrow the list. Use the up and down arrows to select a result and press Enter to open it.

Use **Ctrl+R** or type `/history` to search previous prompts across sessions. Press Enter to put the selected prompt in the editor. You can edit it before sending. Escape returns to the draft you had before the search. In an empty composer, the up and down arrows recall prompts from the current conversation.

When you use `/compact`, the shared session shows the summary below the divider. The context meter resets to zero until the next request measures the shorter conversation. The session cost stays visible when pricing is available.

To go back in an Agent CLI session, type `/rewind` or press Escape twice in an empty composer, and pick a prompt. **Revert files too** removes it with everything after it and puts the files back, **Revert and keep changes** removes only the messages, **Revert only files** keeps the conversation, and **Summarize from here** puts a summary in place of the removed messages. The model writes it, so a long conversation can take minutes. **Cancel** stops it and changes nothing. The summary goes out with your next message, also after you restart Agent. Files you edited after the agent stay as you left them. During a turn the command waits for the end.

The composer takes the terminal's other names too: `/new`, `/rename`, `/branch`, `/add-dir`, `/approvals`, `/cost`, `/diff` and `/ps`. `/cd <path>` moves the session to another folder with its conversation, and `/stats` opens **Usage**.

When auto mode denies a call, type `/auto-review` and allow it once or for this session. `/permissions` lists the calls you allowed for this session and takes an approval back.

These commands of the terminal work in the composer too, during a turn as well:

- `/status` shows the version, session, model, account, permissions, MCP servers and context. `/hooks` lists the hooks the session loaded.
- `/sandbox` limits what the agent's shell commands can write and whether they reach the network. The same choices are in **Settings → Tools**, under **Agent permissions**.
- `/agents` lists subagents, creates one and opens its file for editing.
- `/vim` switches the message field to Vim keys. Escape then goes to NORMAL first, and only a second Escape stops the turn. The setting is also in **Settings → Chat → Editing keys**.

`/init` writes or completes `AGENTS.md`. Sent during a turn, it waits for the turn to end. Put your own prompt in `~/.agents/prompts/init.md` to replace the built-in one.

If a project's `AGENTS.md` or `CLAUDE.md` imports files from outside the project with `@path`, sessions leave them out until you answer. Open **Settings → Tools** with the project's conversation open and choose **Import files** or **Don't import** under **This project**. The answer applies to new sessions, in the terminal too.

Expand **Worked for** to see why auto mode allowed or denied a tool call. A completed foreground agent also reports its status, call count, elapsed time and token usage when available.

A finished edit shows its diff under the call. Longer diffs end with **+N lines**, which opens the rest. Turn off **Settings → Diffs & pull requests → Diffs in chat** to hide them in the window, or set `"inline_diffs": false` in `~/.agents/settings.json` to hide them in the terminal and the window.

After a turn, an empty composer can suggest the next prompt in gray. Press Tab to take it, or type your own. The suggestion comes from the session's small model as a short request of its own. Set `"prompt_suggestions": false` in the same file to stop it.

For work on another computer, see [Remote sessions](remote-sessions.md).

## Edit skills and instructions

**Settings → Skills and instructions** lists the files that sessions load: `SYSTEM.md`, `APPEND_SYSTEM.md`, `AGENTS.md`, `CLAUDE.md`, rules, skills, prompt templates, subagents and memory. It shows the global files, and those of the project you pick at the top once you trust it. Pick a file to edit it, and save with Cmd+S or Ctrl+S. A file marked **Not created** starts to exist when you save it.

- **New** adds a skill, a prompt template or a subagent from a short template.
- The switch beside a skill hides it from sessions in every project, as in **Settings → Tools**.
- **Delete** on a skill removes its whole folder.
- Skills of a plugin or of the app are read-only, because an update writes over them.

Unsaved text stays when you open another file or close Settings. Agent does not quit until you save or discard it. New sessions read a saved change. In a running one, type `/reload`.

## Edit a message with the terminal's keys

The message field knows the keys of `agent` in a terminal:

| Keys | What they do |
| --- | --- |
| Ctrl+P, Ctrl+N | The previous and the next prompt of this conversation. In a longer draft they move between its lines. |
| Ctrl+S | Sets the draft aside. In an empty field it brings the draft back. |
| Ctrl+Y, then Option+Y (Alt+Y) | Puts back the text you removed last with Ctrl+W, Ctrl+U, Ctrl+K or a word deletion, then the ones before it. |
| Option+D (Alt+D), Ctrl+Delete | Removes the next word. |
| Ctrl+_ | Undoes the last edit. |

In a session of `agent`, these work too:

| Keys | What they do |
| --- | --- |
| Option+T (Alt+T) | The next effort level |
| Option+P (Alt+P) | The model picker |
| Option+Shift+P (Alt+Shift+P) | The next pinned model |
| Option+O (Alt+O) | The next speed, as `/fast` |
| Ctrl+B during a turn | The running command or subagent goes on in the background. |
| Ctrl+X Ctrl+S during a turn, on macOS also Ctrl+Enter | The draft and every waiting message reach the model at once. A message with files, or a waiting command, ends the turn first. An older Agent CLI on another computer reads them after its current step. |

On Windows and Linux the window's own shortcuts come first: Ctrl+P opens a file and Ctrl+N starts a thread. To use them in the message field, remove those shortcuts in **Settings → Keyboard shortcuts**. Ctrl+B belongs to the field during a turn and toggles the sidebar otherwise.

A paste of more than 3 lines shows as one tag, `[Pasted text #1 +12 lines]`, and the message carries the whole text. With the caret at the tag, a box over the field shows the first lines. Paste the same text again or double-click the tag to put it all in the field. A key that deletes a word takes the whole tag, and Copy and Cut give the text it stands for. **Paste as Text** never makes a tag.

## Answer a question or an approval with the keyboard

When the agent asks a question, pick an answer with its number or with the arrow keys and Enter. The number after the last option, or typing anything while an option has the focus, starts an answer of your own. In that field, Enter confirms and Shift+Enter, Option+Enter (Alt+Enter) or Ctrl+J starts a new line. On macOS, Ctrl+P and Ctrl+N move through the options too.

With more than one question, Tab, Shift+Tab and the left and right arrows change the question. After the last one, **Review your answers** lists what you picked and which questions you skipped. Choose **Submit answers** to send them, or **Cancel** to give none. Escape, or **Cancel**, ends the turn: tell the agent what you want in your next message.

When the agent asks before it runs a tool:

| Keys | What they do |
| --- | --- |
| 1 or Y | Allows it once. |
| 2 or A | Allows it for this session. |
| 3 or N | Rejects it and ends the turn. |
| 4 | Rejects it with a note that says what to do instead. The agent goes on from your note. |
| Tab | Adds a note to the answer that has the focus. |

Page Up, Page Down and the mouse wheel scroll a question or a command that is taller than its box. The answers stay on screen.

## Use the panels of a CLI session

These commands of `agent` open a panel in a session's message field:

- **`/resume`** lists the saved sessions. For the selected one, Space or Ctrl+P shows its last messages, Ctrl+R renames it and Ctrl+D deletes it after you confirm. Ctrl+A changes between this folder and all of them, and Ctrl+B shows only the sessions of the branch you are on. A session that is open somewhere can't be deleted.
- **`/model`** has a tab for each provider. Shift+Tab goes to the next one.
- **`/memory`** opens the selected document in the editor with Enter, Ctrl+E or Ctrl+G.

A pasted picture shows a thumbnail above the message. Choose it to see the whole picture, and press Escape to close it.

## Update the CLIs of your agents

Open **Settings → Providers → Provider maintenance**. The list shows the CLI of every agent you have turned on: its version, what installed it, and when Agent last asked for a newer one. **Check for CLI updates** asks again, and **Update now** or **Update all** installs what it found.

Agent updates a CLI with what installed it: npm, bun, pnpm, Yarn, Volta, Homebrew, winget (for your user only), or the own updater of Claude Code, Codex, OpenCode, GitHub Copilot, Pi, fx and Muse Code. For a CLI from mise, Scoop, Chocolatey, MacPorts, Nix, uv, your Linux distribution or another place, the list names the command to run yourself, where there is one.

**Automatically update provider CLIs** installs a new version a day after its release, only while no agent works. Use the switch beside an agent to leave it out. An update that fails is tried once more a day later.

The computer does not sleep during an update. Afterwards Agent starts the new version to check it. If that fails, the version from before keeps working: npm, bun, pnpm, Yarn and Volta put it back, and the list says which version runs. On Windows, Agent does not touch a CLI whose program is in use.

To update the agents of a linked computer, pick it under **Computer**. That computer keeps its own choice, also of automatic updates, and runs the update itself. It needs the right to change its settings (see [Change settings on linked computers](#change-settings-on-linked-computers)), and a link with full access to install anything.

## Update everything at once

Open **Settings → About** and choose **Update everything…**. The update button in the sidebar offers it too: when an app update waits, and when a check of the last day found an update for another computer or a provider CLI. Agent asks each part whether it has a newer version: the app, the Agent CLI, your provider CLIs, and Agent on the computers in **Settings → Environments** that you can reach. A computer that is only found on your tailnet is asked once you add it or its listener answers. The list shows what would change on each computer, and what it leaves out and why. It also says what else happens: the installers of provider CLIs may run scripts, and updating the Agent CLI restarts its listener. Nothing changes until you choose **Update**.

Computers update side by side. If one fails, the others go on, and **Try again** repeats only what failed. You can hide the window while it runs; it comes back if SSH asks for a password and when everything has ended. The app restarts last, after a five-second countdown. Choose **Later** to keep working and restart from the update button in the sidebar. Provider CLIs on other computers are not updated from here.

A computer with more than 32 GiB of sessions that the new release has to convert is left alone, this one included. Agent shows the command to run in a terminal on that computer.

The app never installs an older version. To go back, [choose a version](features.md#choose-a-version) of the CLI.

## Move from the old app

Agent 0.1.138 and earlier cannot update to the new app by itself. Install it by hand once; after that it updates itself.

1. Quit the old app.
2. On the [releases page](https://github.com/rokartur/agent/releases), find the newest release whose tag starts with `ade-v`; the others are the CLI. Download the package for your system: `Agent.dmg` for macOS, `Agent.exe` for Windows, and for Linux `Agent.deb`, `Agent.rpm` or `Agent.AppImage`. A beta is marked **Pre-release**.
3. On macOS, open it, drag Agent to **Applications** and replace the old one. On Windows, run it: it also installs Microsoft's WebView2 Runtime if your Windows does not have it. On Linux, install it with `sudo apt install ./Agent.deb` or `sudo dnf install ./Agent.rpm`, or make the AppImage executable with `chmod +x Agent.AppImage` and start it. All three need glibc 2.39 or later, as in Ubuntu 24.04, and the AppImage needs WebKitGTK 4.1 installed. Delete the old `Agent` folder when you no longer need it.

The Linux packages do not update themselves: download the new one. For a Linux app that does, unpack `ADE-linux-x86_64.tar.gz` where you keep apps and start `ade-tauri` in the `ADE` folder. It needs WebKitGTK 4.1 installed too.

Your data stays in `~/.agents/app`, and the new app opens it from there: threads with their history and drafts, settings, keyboard shortcuts, light or dark mode, and the window layout. Terminal tabs do not reopen. A theme you imported in the old app has to be imported again.

To go back, quit the new app and start the old one. It opens the same threads, also the ones you made in the new app, and the same settings. The window layout goes back to the default, and the thread details card shows again if you had hidden it. Do not run both at once.

## Schedule a task

Open **Settings → Scheduled tasks** and choose **New task**. A one-time task uses the local date and time. Recurring schedules follow the clock on the computer running Agent. If Agent is closed when a task is due, it runs once when Agent next opens, even if several intervals passed.

**Runs on** picks this computer or a saved environment. The button beside the model picks the reasoning level of each new thread.

**Upcoming runs** lists the next ten runs of the coming seven days. **Postpone…** moves the next run of a task once, and **Skip next** leaves it out. The schedule itself stays.

A webhook task runs when a program sends a POST request to its address. Turn on **Receive webhooks on this computer** to start the listener on 127.0.0.1. Keep the address private. **Rotate** invalidates the old address. **Deliveries** shows which requests were accepted, filtered or rejected.

An administrator can set `"webhookTasks": false` in the managed `policy.json` and restart Agent. This prevents the listener from starting, blocks pending webhook runs and keeps agents from making webhook tasks. Other scheduled tasks keep their schedules. Removing the restriction restores the device preference on the next launch.

An agent can schedule too: ask it to "run this every day at 9". It makes the task with `agent_schedule_task`, tells you the next run, and can list, change, pause, run or delete tasks with `agent_list_scheduled_tasks`, `agent_run_scheduled_task_now` and `agent_delete_scheduled_task`. The task shows in Settings like your own. Its runs never get more permissions than the thread that made it, and below full access an agent cannot change a task you made. A bot can list its own routines, but only you can make or change them.

## Write a workflow

Turn on **Settings → Labs → Workflows**, open **Workflows** and choose **Definitions → New workflow**. A TypeScript workflow is a `.ts` file with one `export default T3.workflow(…)`. It is saved in `~/.agents/app/automations/workflows/`, and Agent picks up edits made in another editor. Turning Workflows off holds new work and keeps every saved step, so a run goes on from the same place when you turn it back on.

```ts
const { workflow, step, ask, agent } = T3;

export default workflow("release", { version: 1, asks: { gate: "Release gate" } }, Effect.fn(function* () {
  const notes = yield* step(
    "notes",
    { returns: Schema.String, retry: { times: 3, schedule: Schedule.exponential("30 seconds") } },
    Effect.sync(() => "Notes for " + new Date().toDateString()),
  );
  const answer = yield* ask("ship", { title: notes, kind: "gate", choices: ["Ship", "Hold"], timeout: "2 days" });
  if (Option.isNone(answer) || answer.value.choice !== "Ship") return "held";
  return yield* agent("publish", { brief: "Publish the release." });
}));
```

The API is a subset of T3 Code's. A file that uses a name or an option outside it stops with an error that names what is missing.

| Call | Options |
| --- | --- |
| `workflow(name, options, body)` | `version`, `payload`, `returns`, `triggers`, `asks`, `concurrency`, `onEnd`, `resumeAfter` |
| `step(name, options, effect)`, `step.try` | `returns`, `retry: { times, schedule }` |
| `ask(name, options)` | `title`, `choices` (text, or `value`, `description` and `requireReason`), `kind`, `data`, `links` (`label`, `url`), `timeout` |
| `agent(name, options)`, `agent.try` | `brief`, `returns`, `title`, `project`, `thread`, `timeout` |
| `within(pool, options, effect)` | `limit` |
| `wait(name, options)` | `returns`, `channel`, `timeout` |
| `pullRequests.wait(name, pr, options)` | `until` (`checks`, `merged` or `closed`), `timeout` |
| `sleep(name, duration)`, `invoke(name, file, payload)` | |
| `stop(reason)`, `skip(reason)`, `title(text)`, `subject(…)`, `tags(…)` | |
| Inside a step or `onEnd`: `store`, `start(file, payload, { key })`, `runs(filter)`, `cancel(run, reason)`, `signal(address, value, { ttl })`, `signalAll(address, value)`, and the calls of `issues` and `pullRequests` | |
| Triggers | `every(interval)` such as `"10 minutes"`, `daily(time, { weekdays })`, `webhook(name)`, `issues.opened` and `pullRequests.opened` (`project`, `query`; `labels` for issues) |
| Schemas for `payload` | `Tick` for `every` and `daily`, `WebhookRequest`, `Issue`, `PullRequest` |

`Effect` has `fn`, `gen`, `succeed`, `fail`, `sync`, `all`, `map` and `flatMap`. `Option` has `none`, `some`, `isNone` and `isSome`. `Schema` has `Unknown`, `String`, `Boolean`, `Number`, `Int`, `Void`, `Literal`, `Literals`, `optional`, `Array` and `Struct`. Write a duration as a number of milliseconds, as text such as `"5 minutes"`, or with `Duration.minutes(5)`.

- **Retry.** A step that fails runs again up to `times` more. Without a `schedule` it runs again at once. `Schedule.spaced(gap)` waits the same time before each try, and `Schedule.exponential(gap, factor)` waits longer each time. The waits survive a restart. When the tries are used up, the run fails and Agent tries the whole run again after 5, 20 and 80 minutes. A result that does not match `returns` is not tried again.
- **Limits.** `within("deploy", { limit: 1 }, …)` is a lock over the whole section: the run keeps its place while it waits for an answer, between steps and before a retry. `concurrency` limits the runs of one workflow the same way. A run that waits for a place reads **Queued**. A paused run gives its places up and waits for them again when you resume it.
- **Timeout.** When nobody answers a question before its `timeout`, `ask` returns `Option.none()` and the run goes on, also if Agent was closed at that moment. Without a `timeout` the question stays open.
- **Threads.** Each `agent` step starts a thread of its own. Pass the `thread` that the step before it returned to go on in that one.
- **Not supported.** More than one workflow in a file (name another one by its file in `invoke` and `start`), a model, a workspace or a linked environment for `agent`, and a `key` function for `webhook`. Step names with `@pool:` or `@call:` are reserved and refused.

Agents know this API from the built-in skill `durable-workflows`. Turn it off under **Settings → Skills** like any other skill. An agent manages runs with its `workflow` tool; without full access it can only list and show them.

## Work with issues

Choose **Show issues** in the command palette to see the issues of the thread's repository on GitHub, GitLab or Forgejo, or the work items of its Azure DevOps project. Agent signs in through each host's own tool: `gh`, `glab`, `gt`, or `az` with its `azure-devops` extension. Bitbucket Cloud issues are not supported, and Bitbucket Data Center has none.

Narrow the list by state, author, assignee, label or text, then name the filters and choose **Save view** to return to them. Paste an issue's URL into the filter to open it.

**New issue** files one. It offers the repository's Markdown templates from `.github`, `.gitlab`, `.forgejo` or `.gitea`. Choose labels that already exist in the repository. An open issue lets you change its title, description, assignees and labels, comment, react to a comment, close and reopen it. In Azure DevOps you can also move a work item to any state of its type, and labels are its tags. If someone updates the issue while the close prompt is open, Agent asks you to confirm again.

## Let an agent work with issues

An agent in a trusted thread on this computer gets tools for the same hosts:

- `list_issues` and `read_issue` read issues of the thread's repository.
- `create_issue`, `comment_on_issue` and `set_issue_state` write to the host as you.
- `link_issue` links an issue to the thread by its URL or number. `list_thread_issues` shows the links and who added them. `unlink_issue` removes a link and leaves the issue as it is.

The tools are limited to the current thread and project. They are unavailable in private, remote and child threads.

## Let an agent work with other threads

An agent in a trusted thread on this computer can also list, read, search, start, message, stop and file your other threads, manage their queued messages, and add or change projects. It never starts or acts on a thread in a looser permission mode than its own, only reads in plan mode, and changes projects only with full access. Private threads stay hidden. Bots and threads started through a link do not get these tools.

A thread another agent started links to it in the header. The name above a message from another thread opens that thread, and messages that wait for a running turn are listed over the message field in the same way. A deleted thread is only named.

To put a thread under another project, choose **Move to project…** in its menu in the sidebar, or the command of the same name in the palette, and search for the project. The whole conversation moves with it. Files stay where they are. Stop a working thread first. A side chat and a thread that runs on another computer cannot move.

In a Codex thread with OpenAI's **Sound** plugin enabled, type `$sound` and what you want to hear. Agent saves the WAV with the conversation, where it plays also after a restart.

## Add files and format them

Drag files or folders from Finder or Explorer onto the **Files** tree. They are copied into the folder under the pointer, or into the project's folder when you drop them on empty space. A folder opens when you hold a drag over it. A file that is already there is never replaced: the tree names what it left out. Links are not copied.

Right-click a file in the tree, its tab or an attachment you sent and choose **Copy file** to put the file itself on the clipboard. Paste it in Finder, Explorer, a Linux file manager or a web page that takes files. The menu has no **Copy file** for a folder or a thread on another computer.

To format a file when you save it with `Mod+S`, set `"format"` in the project's `agent.json`, for example `"format": "prettier --write"`. Agent appends the file's path to the command. Approve the command in **Settings → Projects → Project scripts** before it runs. Saving after a pause does not format. If the formatter fails, the file stays saved and the editor shows its error.

## Review and merge a pull request

Open the command palette, choose **Show pull requests** and open a pull request. **Summary** has its fields, checks and the **Merge** menu, **Timeline** the conversation and the review, and **Code** the diff. The **More** menu holds the remaining actions. Agent asks before it merges, closes, deletes a branch, reverts or approves a fork's workflows.

To comment on a line, select it in **Code** and press `c`. Line comments stay drafts until you send the review from the bubble in the corner, also on a closed or merged pull request. The drafts and the review's text are kept when you switch tabs, close the app or the host refuses the review. If a host takes the review only in part, what it took leaves the draft and the rest stays. A private thread's drafts are not kept on disk, and no other thread shows them.

If someone pushes while you read, choose **Load new commits** before you merge or send a review.

Each host offers what its own tools allow:

- **GitHub** and **GitLab**: every action, except that only GitHub keeps which files you viewed and lets you approve a fork's workflows. GitLab needs `glab`.
- **Forgejo and Gitea**: merge, auto-merge, reviews, comments, reactions, reviewers and labels. Replying to a thread, resolving it, drafts and the base branch are changed on the host.
- **Bitbucket Cloud**: merge, close, reviews, comments, threads and reviewers. Bitbucket does not reopen a declined pull request. Sign in with an access token, or an Atlassian email and API token, in **Settings → Source control & issues**.
- **Bitbucket Data Center**: merge, auto-merge, close, reopen, drafts, reviews, threads, tasks, reactions, reviewers and branch updates. Save the **Server URL**, with any path below the host, and an **HTTP access token** in **Settings → Source control & issues**. Agent sends the token to that address only and follows no redirect. A plain `http` address shows a warning, as the token is then sent unencrypted. It hides what your server, the repository or your account does not allow.
- **Azure DevOps**: merge, auto-complete, draft, title, description, reviewers, close and reopen, through `az` with its `azure-devops` extension. Agent shows the comments and opens the pull request on the host when you want to write, edit or review.

### Let an agent work with pull requests

An agent in a trusted thread on this computer can list, read, create, update, review and merge pull requests of its repository, answer review threads, link pull requests to the thread and write a review guide for one. A merge names the commit the agent read. If someone pushed since, Agent refuses it and the agent has to read the pull request again.

`ci_logs` reads the log of a check and `ci_rerun` runs it again. They work with GitHub Actions, GitLab pipelines and Bitbucket Pipelines. On Azure DevOps, Forgejo and Bitbucket Data Center, open the check's page instead.

An agent pushes its branch and opens the pull request with `pull_request_create`. When Git would run hooks for that push (`pre-push`, `reference-transaction` or a hook from Git's configuration), a card names the branch, the hook files and the commands first. This applies to every mode below **Full access**, Plan included. **Deny** cancels the push, and Agent asks again at the next one. An agent that calls the tool while no turn runs has nowhere to ask: its branch is pushed with the hooks off, and the result tells it so.

## Give an agent a secret

When an agent needs a password or a token, it opens a card in the thread. Type the value, paste it, or name a 1Password field when 1Password is connected in **Settings → Secrets**, then choose **Save securely**. The value goes to a file that only your user can read and that is deleted after 24 hours. The agent, the conversation and the logs get only the file's name. **Decline** gives the agent nothing.

To give a secret first, open the attachment menu of the message and choose **Add secret**, or type `/secret` anywhere in the message. Name it as a variable, such as `API_KEY`, then type the value or take it from a keychain item or a 1Password field. The secret shows as a chip above the message, where you can change or remove it before you send. The message holds its name and the place of its file, never the value.

A key you paste into a message can be saved the same way. The file stays on this computer, so a stashed prompt that names one cannot be restored in a thread on another computer: secure the key again there.

## Watch a pull request

Open the command palette, choose **Show pull requests**, open a pull request and choose **Watch**. Agent links it to the current thread. Use **Stop watching** to end the watch. Archiving or settling the thread also ends it, and so does stopping the thread's turn with **Stop**: the next message tells the agent which watches ended.

For Forgejo, sign into the repository host with `gt` before opening the list. Agent uses the host in the Git remote. It checks every two minutes, or every 30 seconds while Forgejo checks are running. The watch reports new failures, comments from other people, conflicts and the final merge or closure. A closed pull request ends the watch even when its branch is gone.

An ACP agent in a trusted local project can use `watch_pull_request` and `unwatch_pull_request` with a PR number or URL from that project. The tools only affect the current thread. Stopping a watch keeps the link. Private threads, subagents and remote threads do not receive these tools.

For GitHub, Agent checks merge queue membership separately from auto-merge. It ignores queue information for a different commit. An unavailable queue response leaves the last known membership unchanged. When GitHub identifies required checks, Agent reports their success even if optional jobs are still running. You still hear about optional failures.

## Choose agents and accounts

New threads run on Agent or Antigravity. A thread started earlier with another agent still opens. To offer every agent again, set `"providers": {"showAll": true}` in `~/.agents/app/settings.json`.

In **Settings → Providers → Agent**, sign in to several subscriptions or save several API keys. Each subscription shows how much of its limits is used and when they reset, and each key what it spent on this device in the last 30 days. Limits come from the provider, and Agent asks Claude for them at most every 30 minutes, so a row says how old they are. GitHub Copilot reports none. A key's spending counts from the first version that records it, and only for models with a known price.

**New threads start on** picks the account of a new thread, which shows **Next thread**:

- **Account order**: the account you choose in **Default account for** below the list, or the first one.
- **Soonest reset**: the subscription whose week resets first.
- **Least used**: the subscription with the most room left.

A thread moves to another account when a bar reaches the line on it. Drag the line, or focus it and press ← or →, to give that account a percent of its own; the others follow **Switch accounts at (%)**. An API key waits until no subscription of its provider is left, unless you make it the default account. An OpenAI key goes under **OpenAI (Codex models)** to use it for the models of a ChatGPT subscription. Antigravity keeps its own list of accounts and does the same.

The welcome page signs you in to Antigravity after installing it: open the Google link, paste the code from the page, and Agent starts a test session before it shows **Ready**.

With `showAll`, **Settings → Providers → Codex** can connect a ChatGPT account of its own instead of the Codex CLI's login, and **Use existing CLI** goes back. On that connection Agent hides Fast and Ultrafast and the 5 hour and weekly bars, and links to **Manage usage** instead. A thread follows the switch at its next message and keeps its history.

With `showAll`, GitHub Copilot is an agent of its own, run by your `copilot` CLI. Its turns can be steered, rewound, forked and compacted, and it offers the custom agents of your repository. In **Settings → Providers → GitHub Copilot**, sign in on GitHub.com or with your company's `ghe.com` address: the page shows a code to enter in the browser. The CLI keeps the login, in the system's keychain or, if you allow it, in a file without encryption. A login that comes from the GitHub CLI or a token in the environment is signed out where it is kept. Limits are on the provider's page and in **Usage** once a thread runs. A Copilot thread from an older version goes on as it was, over ACP.

Under **Models** of an agent in **Settings → Providers**, turn a model off to hide it from the model picker, star it, move it up or down, or add one by its ID with **Add custom model**. **Show in Usage** lets the Usage page read the history of Codex, Claude Code or GitHub Copilot. The menu beside an agent's name has **Reset to defaults**, which clears its launch settings, variables and models but keeps its accounts, or **Remove provider** for one you added.

## Check providers in the background

Open **Settings → Background activity** and select **Custom** to change the provider health interval. Enter a value from 30 to 86400 seconds, or 0 to turn off repeat checks. Your custom values stay saved when you switch profiles.

While **Settings → Providers** is visible, Agent checks the default accounts of installed, enabled providers and the account you selected. Repeat checks pause during a turn, while you sign in, and when the computer meets your profile’s pause conditions. They do not start an ACP session to list models.

## Read the app log

In **Settings → Diagnostics**, the recent log refreshes every three seconds while the window is visible. You can also refresh it manually or open the log folder.

## Find a project override

In Settings, choose **This device** and select the layers icon beside a setting. Select a project name to see its override. **Reset all** removes that setting from the listed projects and leaves the device value in place. If the list changes while it’s open, review the refreshed list and try again.

The project view shows where the value comes from. For example, the default thread environment follows the project override, device preference, repository `t3.json`, then the built-in default. You can change device-only settings by switching back to **This device**.

## Review agent feedback

In **Settings → Diagnostics → Agent feedback**, choose when agents may prepare reports. By default, you have to ask for a report. Review the card in the conversation and turn on **Include the conversation** to see which messages would be included. The preview stays in memory until you save it. Quitting the app discards pending previews.

Automatic mode also saves reports you didn't ask for, without conversation text. Reports stay on this computer. Use **Copy report** and **Open issue tracker** to share a saved report yourself. Check the text before posting it publicly.

## Snooze a conversation

Use the clock on a conversation to move it to **Snoozed**. Choose **Wake** to bring it back early. A new unread reply, a question, an approval request or a failed turn can also bring it back. A reply that was already unread when you chose Snooze stays deferred.

## Choose a background for new threads

An empty thread has a dotted picture behind it until its first message. In **Settings → Appearance → New thread background**, pick one of the 15 pictures, such as Horizon, Eclipse or Dunes, or **None** for a plain page. The picture takes the text color of your theme and is dimmed behind the prompt. With high contrast on, the page stays plain.

## Choose the app icon

In **Settings → Appearance → App icon**, pick Agent's mark or one of the 12 bot figures, then the color: white on black, black on white, or one of ten colors on black. The eyes come in 12 moods, such as Happy, Loving, Sleepy or Angry. **Distance** sets how near the figure stands: **Close**, **Medium** or **Far**. On macOS the Dock shows your choice while Agent is open and after you quit it. Finder and Launchpad keep the icon Agent comes with. On Windows and Linux the icon changes on Agent's windows, and a shortcut keeps the icon Agent comes with.

## Publish a theme for this computer

A theme file is JSON. A canvas and an accent are enough, `colors` sets single colors over them, and `variants.light` or `variants.dark` holds the colors of the other mode:

```json
{ "name": "Sea", "appearance": "dark", "canvas": "#0b1220", "accent": "#4ea1ff" }
```

Publish it and show it in the open windows from a terminal, with the app running or not:

```sh
ade=/Applications/Agent.app/Contents/MacOS/ade-tauri
"$ade" theme set ~/sea.json   # publish as "sea" and show it; --id gives another id
"$ade" theme set grove        # a built-in or published theme
"$ade" theme show
"$ade" theme clear            # set none; the windows keep the one they show
```

On Windows the program is `ade-tauri.exe`. The command prompt comes back before the answer is printed; `start /wait ade-tauri.exe theme show` waits for it.

Published themes are files in `~/.agents/app/themes/`, and Agent picks up a change there at once. An id has lowercase letters, digits and hyphens. `system`, `light`, `dark` and the built-in names are reserved. The folder holds up to 32 themes and 2 MiB, 512 KiB each. For a background, put a WebP, PNG or JPEG image of up to 16 MB beside the file under the same id, such as `sea.png`, and place it with the theme's `css`: `.chat-body { background: var(--theme-background-image) center / cover no-repeat; }`. CSS stays off until you turn on **Allow custom CSS** for the window.

A window takes each set once, so the theme and mode you choose after it stay. Under **Settings → Appearance → Themes** these themes read **Published**. **Customize** saves a copy of your own. A theme of your own with the same id is shown instead of the published one.

An app connected through MCP can do the same with `agent_theme_read` and `agent_theme_set` when you allowed it to operate tasks.

## Read math in replies

In Settings, open Appearance and turn on **Render math**. Agent draws inline and display formulas and fenced math blocks locally. Copy a formula from a reply to get its TeX source. Prices such as $5 and $10 stay in plain text. If a formula cannot be rendered, you can still read its source.

## Read data in replies

Agent renders a closed `ui` code block as a report. A row of values stacks when there is too little space for the columns. For example, a reply can show a progress bar beside a count with this block.

```ui
{"row":[{"stat":42,"label":"Tests passed"},{"progress":0.84,"label":"Complete"}]}
```

A report can also contain Markdown, a timeline, a sparkline or a chart. The first row of a chart names its series. While the block is arriving, you can read the source. If a node is invalid, you can copy the source and read the error below it.

## Let an agent change MCP servers

Ask an agent in a thread to add, change, switch off or remove an MCP server, for every project or for this one. It sees your servers without their secrets. A thread without full access shows you the command or address of the server first, and nothing is saved until you approve it. A secret goes in the private card the agent opens, not in the conversation. New threads use the change. A project's server goes into the project's `.agents/mcp.json`, which takes no secret in a variable, an argument or the address: name an environment variable as `${NAME}` there.

An app connected through MCP needs full access for this.

## Keep an approval of Agent's tools in Codex

When Codex asks whether it may run one of Agent's own tools, such as the browser, **Always allow in this project** keeps your answer for that tool, project and Codex account. **Settings → Tools** lists these tools for the project you picked. **Revoke approval** makes Codex ask again at the next call.

## Use the app of an MCP server in a reply

A tool of a Codex session's MCP server can show an app under its call. The app asks before it runs a tool that changes something, sends a message, opens a link or saves a file. What it tells the agent goes with your next messages, also after the agent or Agent itself restarts. `/clear` in a Codex session ends that: the messages stay above a **New session** line, and Codex starts anew without them and without what the apps said. An app above the line stays usable but can no longer tell the agent anything. To go on with the earlier conversation, fork it from a reply above the line.

## Check usage

Open **Usage** with Cmd+U on macOS or Ctrl+U on Windows and Linux. Press **C** for cost, **T** for tokens or **L** for limits. In Cost or Tokens, use **[** and **]** to change the period. Choose **Usage access** to allow or stop reading another agent’s local history.

A provider may report a charge without specifying its cache rate. In that case **Cache savings** shows **Unavailable**. If a session log cannot be read during a limits refresh, the previous figures stay visible. Restore access to the log and choose **Retry**.

In **Cost** or **Tokens**, open **Model prices**. Choose a model and enter four prices in USD per million tokens, including zero for a free rate. These rates apply only to requests with no provider charge or catalog price. To group a model under a different ID and use that model’s rates, enter the ID in **Map to** and save the mapping. A mapping replaces the custom price for the original ID. You can remove a mapping later. Prices and mappings stay on this device.

Limit bars show the remaining allowance by default. In **Settings → General**, select **This device** and turn on **Show usage consumed** to show the percentage used. Warnings still depend on how much you have used.

When several accounts report the same subscription window, Usage shows a combined bar above their individual reports. Each account counts once, using its latest report across hosts. ADE matches named logins by provider and account name. Default logins on different hosts stay separate. Each account has equal weight because the reports omit plan capacity. A window that has already reset is left out of the average.

Usage reads the last 92 days of history by default. Set `usageHistoryRetentionDays` in `~/.agents/app/settings.json` to a positive number of whole days or `"unlimited"` and refresh Usage. The selected chart period still applies. Changing this setting leaves the original journals intact.

Type `/wrapped` at the start of a message, or choose **Open Wrapped 2026** in the command palette, to see your year on this computer: your prompts, models, spend at API prices and longest thread. It reads the same history as Usage and sends nothing. Its comparisons use numbers about T3 Code users that come with Agent. The last card can be copied or saved as a PNG, and shows no project, thread title or amount of money.

To filter usage, add `usageModelFilter` to `~/.agents/app/settings.json` and refresh Usage. For example, this keeps requests for two original model IDs and excludes one provider’s requests for the second model.

```json
{
  "usageModelFilter": {
    "include": [{ "model": "alpha" }, { "model": "beta" }],
    "exclude": [{ "provider": "openrouter", "model": "beta" }]
  }
}
```

Omit `include` to start with every model. An empty `include` selects none. The filter ignores malformed entries, matches exact IDs before applying mappings, and applies to cost, token counts, and the session breakdown. It leaves the original journals intact.

### Read usage from a terminal

With Agent running on this computer, run its desktop executable from a local terminal. Each successful command prints one JSON object.

```sh
ade=/Applications/Agent.app/Contents/MacOS/ade-tauri
"$ade" usage limits
"$ade" usage tokens --since 2026-12-01 --until 2026-12-07
"$ade" usage cost --since 2026-12-01 --until 2026-12-07
```

Dates include both endpoints in the app’s local time zone. Each omitted date defaults to today. Select at most 400 days. Use `--base-dir DIR` or set `T3CODE_HOME` to select the running app’s data directory (normally `~/.agents/app`). The flag takes precedence. The command reaches Agent over a local socket that only your account can open, and it rejects SSH sessions.

`limits` reads cached observations without contacting providers. Check `accessRequests` before using token and cost totals. You can grant access in **Usage access**. The report itself leaves permissions unchanged. A nonzero `unpricedRecords` count means the cost excludes some requests. Check `cacheSavingsStatus` before treating zero savings as a measured value.

## Take back a settle, archive or unpin

After you settle, archive, snooze or unpin a thread, **Undo** stays at the bottom of the sidebar for five seconds. Press Cmd+Z on macOS or Ctrl+Z elsewhere to use it, also from the message field until you type again. An undo that comes after a newer change to the thread does nothing and says so.

## Let an agent sort conversations

With thread groups on, an agent can sort conversations too: `agent_thread_organize` puts one in a group, makes a new group or takes it out, and `agent_thread_list` says which group each is in.

## Get a new worktree sooner

In a large project the files of a new worktree take a while to check out. Turn on **Settings → Worktrees → Creation → Advanced → Fast worktree checkout**.

On Windows and Linux, Agent then makes the worktree while you type the first message of a thread that starts in one. It has no branch until you send. It goes away when you empty the draft, when you leave it alone for five minutes, when the branch it starts from changes, and when you quit Agent. If you write a file into it before that, it stays. Nothing of the project runs in it before you send. It needs Git 2.36, and a project with sparse checkout or its own worktree layout gets its worktree when you send.

On a Mac, Agent keeps a copy of the last checkout and clones it instead. That needs Git 2.42 and an APFS disk.

## Let an agent move its thread to a worktree

Ask the agent to go on in a worktree of its own. It calls `agent_worktree_handoff` with a name for the new branch, and the thread shows that branch at once. The next turn works in the new folder and knows the conversation so far. Files you have not committed stay in the old folder. The setup script runs only when you approved it and the thread has Full access; git hooks of the project also need Full access. A thread that is already in a worktree cannot move again. Agent's own CLI uses its `EnterWorktree` tool instead, and the thread follows it.

## Keep a thread working while the agent waits

An agent can end its turn while a command still runs, such as a long build. With `agent_background_wait` it names the commands it waits on. Until they end, the thread shows as working, sends no finished notification and keeps the computer awake as a turn does. If only you can end the command, such as a sign-in, the thread shows that it needs you. A dev server the agent did not name holds nothing. Stop ends the wait too.

## Rename a conversation

Focus a conversation in the sidebar and press F2. Enter saves the new title. Escape keeps the old one.

For a writable Agent CLI session, open the title menu or right-click the sidebar row and choose **Regenerate title**. Wait for the current turn to finish first. The CLI asks the model for a title based on the first prompt. This leaves the conversation history unchanged. If the model rejects the request, the old title remains. Try again from the menu or enter a name with F2.

To assign a shortcut, bind `thread.regenerateTitle` in `~/.agents/app/keybindings.json`. This command has no default shortcut.

## Keep agents working after you close the window

Turn on **Settings → Background activity → Keep working after the window closes**. Agent then has an icon in the macOS menu bar or the system tray, and closing the window hides it while the agents work on. Click the icon to bring the window back, or right-click it for **Open Agent** and **Quit Agent**. On macOS the Dock brings the window back too. Quitting from the icon, the menu or the keyboard always ends Agent, and asks first while an agent works. Some Linux desktops, such as GNOME without an extension, have no tray. There, closing the window quits as usual.

## Fold background updates

When subagents finish or a watched pull request changes, an agent often sends one short update after another. Turn on **Settings → Labs → Fold background updates** to fold such an update once a newer reply arrives. The newest reply, the answer to your own message, updates of 400 characters or more, those with an image, and the one you replied to stay in sight. Choose **Worked for** above the answer to see them all, or search with Cmd+F or Ctrl+F. The switch is for this device only.

## Delete old tool calls

Turn on **Settings → Labs → Delete old tool calls** to let Agent shrink its own thread logs in `~/.agents/app/sessions` once they pass 1 GiB together. It checks every six hours and removes finished tool calls and reasoning from subagents idle for two days and from other threads idle for 30 days. Messages, failed calls, subagents and results shown as cards stay, and you can go on with the thread. Threads that work, are open or are side chats are left alone. The deleted data cannot be recovered. The journals of Agent CLI stay as they are, because a resumed agent reads its context from them.

## Open a conversation in a separate window

On desktop, open **Settings → Labs**, acknowledge the warning and turn on **Thread pop-out windows**. Click the conversation title or right-click its sidebar entry and choose **Pop out into window**. You can also find this action in the command palette or assign a shortcut to `thread.popout`.

Choose **Show window** to bring the detached chat to the front without moving it. Use **Return to main window** in the separate window or **Bring back here** in the main window. The separate window saves the draft before returning the conversation. If saving fails, leave that window open and retry after correcting the error. Turning the Labs option off prevents new conversation windows and leaves the return action available.

A terminal can move between windows without restarting its shell. Browser pages stay in the main window. Choose **Return to main window to view browser** to go back to the page.

## Work in the terminal

A program that asks for the kitty keyboard protocol gets it, so Shift+Enter starts a new line in Codex and Neovim tells Ctrl+I from Tab. The keys that copy, paste and scroll the output stay with Agent.

A program that uses the mouse, such as Vim with `mouse=a`, gets your clicks and drags. To select text there, hold Option on macOS or Shift on Windows and Linux.

### Open pages in the thread's browser

Choose **Settings → Browser → Open links in → Built-in browser**. A web page that a program opens in a thread's terminal, or from a command the agent runs, then comes to the browser panel of that thread, also while you look at another one. With **Your default browser**, the default, pages open there as before. Sign-in pages, such as `accounts.google.com` and `github.com/login`, always open in the system browser, where you are signed in.

| System | What Agent catches |
| --- | --- |
| macOS | Programs that read `BROWSER`, such as `npx vite --open`, `gh browse` and Python's `webbrowser`, and `open http://…` |
| Linux | Programs that read `BROWSER`, and `xdg-open http://…` |
| Windows | Programs that read `BROWSER`, such as `npx vite --open`, `gh browse` and Python's `webbrowser` |

`open` and `xdg-open` with a file, a folder, an app (`open -a Safari …`) or any other kind of address work as they do without Agent. So does everything when Agent is closed.

These still open in the system browser:

- Programs that talk to the system themselves: `start` and `explorer` on Windows, AppleScript on macOS, `/usr/bin/open` by its full path.
- Everything that reads `BROWSER` when you set that variable yourself, or when the path of Agent's folder (on Windows, of Agent itself) has a space in it.
- Commands of an agent whose sandbox lets it reach no other program, such as Codex in its default sandbox, and commands in a container or over SSH.
- Pages of private and archived threads, and of threads on another computer.

### Use the look of Ghostty

If this computer has a Ghostty config, terminals take its colors and font, light and dark themes included. What you choose in **Settings → Appearance** wins over it:

- Colors: a theme other than the default one, or high contrast.
- Font: a code font, or a terminal font under **Separate fonts**.
- Size: a code font size other than the default one, or **Separate fonts** turned on.

Agent reads the config before the first terminal opens. Restart Agent after you change it.

### See the output after a restart

When Agent quits or crashes, its shells end. The next start shows the output of each terminal tab again, up to 8 MiB, with a new shell below the line **Restored after a restart, new shell below**.

The output is in `~/.agents/app/terminal-tabs` as plain text that only your user can read. It can hold secrets that a program printed. Close the tab to delete its output. Terminals of private, side and remote conversations save nothing.

## Attach a window from another app

On macOS, choose **Attach a window snapshot** in the composer's add menu and pick a window. The draft gets its picture and a note. The note lists the window's elements with their roles, nesting, state and place in the picture, read through macOS Accessibility. When a window has too many elements for the note, the note holds its text instead. Reading ends after about three seconds: a slow app gives the elements read until then, and one that does not answer gives the picture alone. ADE never adds text from another document: if the title and place do not identify exactly one window, the note says that no text could be read.

To capture the front window of another app with a shortcut, open **Settings → SnapShots** and turn on **Enable SnapShots**. The default shortcut is both Shift keys together. Select it to record another pair of modifier keys. The old pair stays off while you record. ADE attaches the snapshot to the open local draft, or to a new one, and comes to the front. Nothing is sent.

Pictures need the Screen Recording permission, and the note and shortcut need Accessibility. Turn off **Include accessibility text** to attach only the window's name with its picture.

## Comment on a page

Choose **Pick an element for the message** in the browser toolbar. Click an element to attach its details immediately, or choose **Comment** before clicking to add a note and a screenshot. For a smaller image, choose **Select area** and drag across the part you want to share. Type your comment or use the microphone if dictation is available. **Attach to draft** adds the note and image without sending them. Press Escape to cancel.

When an agent opens a page in the active conversation, the preview floats over it. Use the arrow to move it to the other side or expand it to fill the window. To open future pages in the browser panel instead, turn off **Settings → Browser → Floating browser preview** under **This device**.

## Let agents use the browser

An agent can open pages in the browser you see, read them, click, type and record the tab. Its tabs are in the right panel while you are in its conversation, start without sound and use your default browser profile, including your logins. An agent cannot reach the tabs of another conversation.

The agent can also read a tab you opened yourself, if you last opened a page there beside its conversation. That includes a page where you are signed in. The bar described below appears in your tab once the agent looks at it. The tab stays yours: the agent can only look until you choose **Release control**, and it cannot close the tab.

The bar under the address shows who has the tab. Choose **Take control** to stop the agent there, also while it waits for something on the page. It can still look at the page but not change it. A script it already started in the page may still finish. Choose **Release control** to hand the tab back. When a page of an agent asks a question, it appears under that bar. Only whoever has the tab can answer it. **Take control** does not block your own clicks before you use it, so take the tab first if the agent is still working in it.

To keep agents out of the browser, turn off **Settings → Browser → Agent browser access**. A project can have its own choice: pick the project at the top of the page. The change applies when an agent's session next starts, so one that is running keeps the browser until then. With access off, Agent also stops turning on Claude in Chrome by itself. A `--chrome` launch argument you added for Claude still turns it on. Private chats, sessions on another computer and bots do not get this browser.

## Record a browser tab

Open a page, then choose **More browser actions → Record tab…**. Choose 30 or 60 FPS and the cursor, click and browser shortcut overlays, then select **Start recording**. You can also change these defaults in **Settings → Browser → Tab recording**. The frame rate is a target. Complex pages and slower machines can produce fewer frames.

The recording includes visible page content, including text on the page. It has no audio. The shortcut overlay displays browser commands such as Find and Reload. Click and shortcut overlays start off. Hide sensitive content before recording.

Select **Stop recording** to save a WebM video in Downloads. **Copy path** copies its location and **Show in folder** opens the containing folder. Leaving the active tab also stops capture. ADE limits the video to 1920 × 1080 and stops near 60 MiB. Stopping before the first frame creates no file.

## Use Agent as your default browser

On macOS, choose **Agent** in **System Settings → Desktop & Dock → Default web browser**. Links from other apps and HTML files you open then show in Agent. You can switch back there at any time.

If the browser is open in the current conversation, the link opens there in a new tab. Otherwise Agent starts a conversation without a project and gives the browser the whole panel area. A pull request link opens in the pull requests view when one of your projects has that repository. To open pull requests as web pages instead, turn off **Open pull request links in the app** in Settings.

## Inspect a page

Choose **More browser actions → Open DevTools** to inspect the page of the current tab in a separate window.

## Choose a browser profile

In **Settings → Browser → Browser profiles**, choose the default for new tabs. To open another profile, click **New panel tab** in the right panel and open the submenu beside **Browser**. Choose **Incognito** for a temporary session. Duplicating a tab keeps its profile. For a separate sign-in, choose a different profile.

To sign out of websites in one profile, open its options in **Settings → Browser → Browser profiles** and choose **Clear cookies and cache**. This affects every tab in that profile. **Remove profile and data** also removes the profile from the list. If the browser used that profile during this run, Agent deletes the remaining files on the next launch.

If a page crashes, Agent tries to reload it up to three times in 30 seconds. After another crash, choose **Reload** to try again. Reloading can discard text you entered on the page.

## Import cookies from another browser

To stay signed in to the sites you use elsewhere, open **Settings → Browser → Browser profiles**, choose **Add profile** and pick a browser under **Import from**. The menu lists the browsers on this computer that have cookies. Choose the profile to copy from and where the cookies go: a new profile, named after the browser, or one you already have. The import is a one-time copy. Later changes in the other browser do not follow.

| Browser | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Chrome | Yes | Yes | No |
| Safari | Yes | – | – |
| Firefox | Yes | Yes | Yes |
| Zen | Yes | Yes | Yes |
| Helium | Yes | Yes | Yes, unless its cookies are sealed to the browser |

Quit Chrome, Firefox, Zen or Helium before the import. Safari can stay open. macOS asks for access to the browser's Keychain item when you import from Chrome or Helium. On Linux the keyring may ask you to unlock it.

Safari's cookies are behind **Full Disk Access**. The wizard opens the page in System Settings and continues once Agent has the access. If it does not notice, quit and reopen Agent. You can turn the access off again after the import.

Some cookies stay behind, and the summary counts them and names their sites: partitioned cookies, which work only inside another site, cookies of a Firefox container, and ones that cannot be decrypted or read. Agent never shows or logs a cookie's value. It reads the other browser's files without changing them.

An administrator can set `browserCookieImport` to `false` under `limits` in the managed `policy.json`. The menu then says whose policy forbids the import, and Agent refuses one that is asked for in any other way.

## Let an agent use a simulator or phone

In **Settings → Devices**, enable **Use devices** to open the panel. To share it with an agent, also enable **Agents can use devices** and start a new thread. Turning off access blocks the next call through the device tools.

For local app automation, Agent can use an existing `agent-device` executable on its search path. Opening a device returns the executable path and arguments for that device and thread. It does not install or start the program. The CLI runs with the agent’s shell permissions. Turning off the device tools does not revoke shell access or stop an independently launched program. SSH devices use the built-in tools.

## Set up another computer over SSH

Sessions on another computer run over [Tailscale](remote-sessions.md). Agent uses SSH to set that computer up, check it, and start or stop its listener. Without Tailscale here, **Settings → Environments** shows what to install.

1. Under **Settings → Environments**, choose **Add environment → SSH**. Pick a host from `~/.ssh/config`, or enter `user@host`.
2. Confirm the host key. Compare the fingerprint with the one on that computer.
3. If the host asks for a password or a verification code, type it in the window. Agent passes it to `ssh` and does not store it. **Decline** ends the attempt.
4. Choose **Set up…** and review what it does. Agent installs the CLI if it is missing, then starts the listener.

The host must run macOS or Linux on arm64 or x86_64. **Check** says when it does not, before anything is downloaded.

**Stop listener…** ends access to that computer and leaves its running sessions alone. **Forget** only removes it from this device's list. If you open Agent on the host itself, its listener and sessions stay as they are. When the host runs a newer Agent CLI than this computer can talk to, the row names the version to update to.

A host with a second factor asks for it on every action. To sign in once, let SSH share the connection in `~/.ssh/config`:

```
Host box
  ControlMaster auto
  ControlPath ~/.ssh/cm-%C
  ControlPersist 1h
```

A forwarded port cannot ask for a password or a code. For such a host it works while a shared connection is open, for example after `ssh box` in a terminal. SSH on Windows has no shared connections, so use a key there.

## Pair another device

Client access starts off. Open **Settings → Sharing & access** and review the address before turning it on. The listener binds to this computer's loopback interface. To use it from another device, you need a route to the listener such as an SSH forward or an HTTPS proxy you control. Adding an address in Settings tells Agent which name to accept. You still need to set up the route. On a network you trust you can turn on network access instead.

Choose **Create link**. Review the permissions, select the address the device will use, then scan the QR code on the device. Keep the link and code private. Each link works once and expires in five minutes. Under **Clients**, revoke a device if it is lost or you want to change its permissions.

**Clients** lists each device once, with a column for this computer and for every linked computer that lets this one change its settings. Agent matches devices by name, so give a device the same name on every computer. **Revoke everywhere** asks first, then revokes the device on each computer with a full access link. A computer that is offline or refuses stays listed under **Not revoked on**: revoke the device there when it is back.

**Change pull requests and issues** lets the device file, edit, comment on, close and merge on the repository's host, as you. Without it the device only reads them. A device you paired before this permission existed does not have it, so pair it again to add it.

**Read files** lets the device list the files of a thread's folder and read its changes: the commits of that thread, and no other worktree's. A device you paired when this permission listed files alone still does only that, so pair it again to read changes.

### Reach this computer over your local network

With client access on, turn on **Network access** and read what it opens. Agent then listens on this computer's address on your network as well, for example `http://192.168.1.20:41234`. Choose that address in **Create link** and scan the QR code with a device on the same network.

The connection is plain HTTP. Others on the network can read your threads and copy the key that keeps the device paired, so use this only on a network you trust. Elsewhere, use Tailscale HTTPS or an SSH forward.

- Turning it on or off restarts the listener and disconnects the devices that are connected. Turning client access off turns network access off too.
- If this computer is on several networks, choose the ones to open. Public addresses, your tailnet and most VPNs are not listed. Some VPNs look like a network adapter, so check the name beside each address.
- Agent opens the port only on the networks you allowed. It knows a network by its address range and its router. When this computer joins another one, or you replace the router, the port stays closed until you choose **Allow this network**. A network without a router is known by its range alone.
- A device paired this way connects on that network only. If your router gives this computer another address, pair the device again, or reserve an address for this computer in the router.
- Terminals, other apps (MCP) and linked computers do not work over it. They need HTTPS or this computer itself.

If the page does not open, check that this computer's firewall lets Agent accept connections.

### Organize threads from the device

Open a thread's actions on the device to pin, settle or archive it, or to move it up or down among pinned or active threads. The order and the sections belong to the computer, so the app's window and every paired device show the same list. If two devices move threads at the same moment, both moves apply in turn. A move of a thread that someone else filed elsewhere meanwhile is refused.

Without a connection, pin, settle and archive wait on the device. The row shows **Pending** until the computer has the change. If the thread changed on the computer in the meantime, through a new turn, a question, a move or another filing of that thread, the computer's state stays and the waiting change is dropped. Moving a thread up or down needs the connection. Changes to private threads never wait on the device.

### Give a browser terminal access

A terminal can run programs and change files with your operating system privileges, including files outside the project. Only grant this to a browser you control.

1. With client access on, choose **Allow terminal pairing** and confirm.
2. Choose **Create terminal link**. Review the separate grant for reading threads and running shell commands. Confirm and use the link over HTTPS or loopback, not over the local network.
3. On the device, open a thread in a trusted project and choose its terminal. Private threads and threads with a permission limit cannot open a device terminal.

Under **Device terminals**, end one shell or all of them. Ending a shell can lose unsaved work. **Turn off terminal access** also cancels unused terminal links and revokes devices paired for terminal access. Ordinary device pairings stay in place.

## Run Agent without a window

On a computer without a screen, such as a Linux server, `serve` runs Agent in a terminal and shows it in a browser. It works on macOS and Linux:

```sh
ade=/usr/lib/agent/ade-tauri # on macOS /Applications/Agent.app/Contents/MacOS/ade-tauri
$ade serve --trust ~/code/shop
```

It prints an address, a code, a link and a QR code. Open the link, or open the address and type the code. In the browser you can start threads, answer approvals, read a thread's changes and comment on them, and use a terminal. On a wide screen the changes and the terminal open beside the thread. The code pairs one browser within 5 minutes. For a code for another browser, run the `kill -USR1` command that `serve` prints.

| Option | What it does |
| --- | --- |
| `PROJECT` | Adds a folder to your projects. Name as many as you like. |
| `--trust` | Trusts those folders, as you would in the window. Without it their threads have no terminal in the browser. |
| `--port PORT` | Listens on this port. Without it, on the port of the last time. |
| `--lan`, `--lan=ADDRESS` | Lets the local network in. `ADDRESS` is this computer's own, needed when it is on more than one network. |
| `--address URL` | The address of a route you made to this computer, such as Tailscale HTTPS. The link then opens there. |
| `--no-terminal` | Gives the browser no terminal. |

Only the computer itself can connect unless you say otherwise. To reach it from your laptop, forward the port with the `ssh -L` command that `serve` prints, then open the link there. `--lan` goes over plain HTTP: anyone on that network can read what the browser shows, and there is no terminal over it. With `--address`, the address must already lead to the port: for Tailscale run `tailscale serve --bg PORT` first.

Agent keeps the threads, settings and paired devices it has with a window. The options of `serve` hold while it runs and change nothing in **Sharing & access**. Two Agents never run on the same data: `serve` refuses to start beside an open window, and opening the app while `serve` runs opens the browser instead. A browser paired with a terminal is refused later by the app, until you choose **Allow terminal pairing** there. Its terminal does not come back with that: pair it again for one.

`serve` refuses to run as root, because whoever pairs runs programs as its user. Ctrl-C or `SIGTERM` ends it, with the terminals it opened. As with a window, a thread runs in a process of its own: a turn in progress goes on, and the next start shows it. It does not update itself.

To keep it running on Linux, make it a service of your user in `~/.config/systemd/user/agent.service`. The login shell gives it your `PATH`:

```ini
[Service]
ExecStart=/bin/sh -lc 'exec /usr/lib/agent/ade-tauri serve --port 4100'

[Install]
WantedBy=default.target
```

Start it with `systemctl --user enable --now agent`, and let it run without a login with `loginctl enable-linger`. The code is in `journalctl --user -u agent`, with the `kill -USR1` command for a new one.

## Choose where dictation is transcribed

Open **Settings → Voice** and pick a place under **Transcribe with**. **Automatic** uses an engine on this computer and never sends a recording away.

- **On-device (Apple)** needs macOS 26 or later. **Whisper (local model)** needs `ffmpeg`, a downloaded model and, on macOS and Linux, `whisper-server`. With a Parakeet, Canary or Moonshine model the entry carries that name and needs only `ffmpeg` and the model.
- A linked environment is listed by its name. Agent records here and sends the finished recording there, where the local model chosen on that computer transcribes it. The link must allow more than reading threads, and both computers need this version of Agent or later.
- **OpenAI**, **Grok**, **OpenRouter** and **ElevenLabs** need your own API key, and the provider charges your account. Paste a key, or give a `keychain:` or `op://` reference. For OpenRouter you can choose **Sign in with OpenRouter** instead. Agent offers only the OpenRouter models listed with zero data retention.

A key you paste or sign in for goes to the system keychain: the login keychain on macOS, Credential Manager on Windows, or the desktop keyring on Linux, which needs `secret-tool`. `settings.json` holds only a reference to it.

If the place you chose cannot be reached, dictation ends with an error that names it. Agent does not send the recording anywhere else and does not switch to an engine on this computer. Choose another place yourself, or try again. Dictation also ends with an error, and the recording is not sent, when you replace or remove the provider’s key while you speak.

### Pick a local model

**Settings → Voice → Local models** lists the models Agent can download: Whisper, Parakeet, Canary and Moonshine. **Filter by language** leaves those that hear a language. Each row shows the languages, the license, the size, and marks for speed and accuracy.

Before a download Agent looks for the same file in the caches of Handy and Hugging Face. **Use existing** copies a file you already have: a Whisper GGML `.bin` file, or a Parakeet, Canary or Moonshine `.gguf` file. A file is kept only when its size and SHA-256 are those of a model in the list. Core ML, ONNX and MLX models cannot be imported.

A Whisper model is shared with `/voice` in the CLI. The CLI cannot run the other families, so choosing one of them leaves its `voice_model` as it is. Parakeet, Canary and Moonshine use the GPU on a Mac and the processor on Linux and Windows. On an Intel or AMD computer they need AVX2, and so does Whisper on Windows.

## Choose what reads replies aloud

Open **Settings → Voice → Read aloud** and pick a voice under **Read with**. **Play preview** lets you hear it. The choice is saved on this device.

- **System voices** come with your operating system. **Off** removes the **Read aloud** button from replies.
- **Local voice** reads on this computer and sends nothing anywhere. Download one of Kokoro, Qwen3-TTS, Piper, Kitten TTS or Pocket TTS; each row shows its languages, license and size. The first download also fetches the engine that runs them.
- **Grok TTS**, **OpenRouter** and **ElevenLabs** get the text of each reply you read aloud, and the provider charges your account. They use the same key as dictation. Agent switches to the provider only after you save a key or, when there is one already, confirm the choice. An `op://` or `keychain:` reference is not opened until you read something or choose **Choose a voice**.

If a cloud provider has no key, or the local voice is not on this device, **Read aloud** opens this page, which says what is missing. It does not read with another voice instead. If a file of the engine that runs local voices was changed on disk, Agent does not run it. It removes the engine and asks you to download the voice again, which fetches only the engine.

The word being read is marked in the reply, and a click on a word goes on reading from there. For a voice whose sound Agent plays, a local or a cloud one, that word is an estimate unless you download **Word timing** (about 200 MB) on the same page. With it Agent finds each word in the sound, on this device, so the mark follows the voice and reading starts right at the word you pick. Words outside the Latin alphabet, and numbers, are still estimated between the ones it finds. Without a graphics processor finding them can take longer than the sentence lasts, and then its words stay estimated. The model is licensed for non-commercial use only (CC BY-NC 4.0). A system voice tells Agent itself which word it says, or the word is estimated.

Before a download Agent looks for the same file in the Hugging Face cache. **Use existing** takes a `.gguf` file you already have, when its size and SHA-256 are those of a model in the list, and downloads only what it needs beside it. Voices are kept in `~/.agents/models/voices`, which can hold several gigabytes; **Delete** removes one that is not in use. Qwen3-TTS 1.7B needs a graphics processor and about 7 GB of free memory.

## Link two of your computers

Both computers need Agent. On the one to link to, turn on client access and add an address the other can reach. Then open **Settings → Environments → Linked environments**, turn it on and choose **Invite…** and **Create code**. **Copy pairing link** beside the address gives you an `agent://pair` link. Open it on the other computer within five minutes and choose **Link computer**. The code in the link works once, so keep the link private. If linked environments are off there, the question says so and your answer turns them on. Agents then start threads on the linked computer that ask before commands and file changes. You can change this access in the same settings.

You can also enter the address and the code by hand under **Link…**.

From a terminal of the computer that links, with Agent running there:

```sh
ade=/Applications/Agent.app/Contents/MacOS/ade-tauri
pbpaste | "$ade" environment link https://studio.example.ts.net --access approval-required
"$ade" environment link --from links.txt
"$ade" environment list
"$ade" environment unlink Studio
"$ade" environment name "Kitchen Mac"
```

`link` reads the pairing code from standard input, never from the command line, where other programs could see it. `--from` takes a file with one address and pairing code per line, or `-` for standard input. `list` asks each computer whether it answers now. `name` names this computer and `name --reset` goes back to the system's name. Add `--json` to any of them for machine-readable output. A policy with `linkedEnvironments: false` refuses linking here too.

## Change settings on linked computers

Turn on **May change this computer's settings** when you create the code, on the computer to be changed. It is off by default, and links made before this version do not have it. **Stop** beside the linked computer takes the right back. To give it again, make a new code.

On the other computer, open Settings and choose a scope beside **Applying settings for**:

- **All computers** changes a setting on each of them. **Mixed** marks one that they hold differently, with the value of each under it.
- One computer changes that one alone.
- A project changes it on every computer that has it, and a checkout on one. The value is kept for that project and wins over the computer's own `settings.json`. **Reset** takes it away again.

The page names each computer that a change did not reach, and why. A computer that is offline keeps its values, and Agent does not try again later. A computer with an older version of Agent says that it cannot be changed from here.

The level of the link holds for settings too. A read-only link changes none. Environment variables, setup and cleanup scripts, project scripts, files shared with worktrees and MCP servers need full access, as does letting agents use the browser or opening the preview tunnel. An agent cannot be set to start in a looser permission mode than the link has. The computer that is changed checks all of this, and its organization's policy wins.

Program paths, launch arguments, an agent's own environment and folders are changed only on the computer itself. The value of an environment variable is not shown: you see that it is set, and can name where that computer keeps it with `keychain:<service>` or `op://vault/item/field`. An MCP server shows its name, and with full access its host or program, but not the rest of its address or its arguments. Scripts show only with full access; a lower one shows that a script is set. Agent masks what looks like a secret in a script and does not send it, but it cannot recognize every secret, so keep them out of scripts.

The language and whether the thread details card shows belong to the window, so no other computer changes them. Agent moves your earlier choices there once, out of `settings.json`.

## Open Agent from a link

`agent://` links open in the running window, or start Agent when it is closed. `agent://threads/<id>` opens a conversation. `agent://new?prompt=<text>` puts the text in the draft of a new conversation and sends nothing. The link belongs to the installed app: macOS reads it from the app, and on Windows and Linux Agent registers it at each start. On Linux this needs `xdg-mime` from xdg-utils.

## Use Agent in another app

Choose **Use Agent in another app (MCP)** from the command palette. Select the app and the access it needs. Review any sign-in request in **Sharing & access**. If the app or requested permissions are unfamiliar, deny the request.

You choose one of five access levels for each app:

| Level | What the app can do |
| --- | --- |
| **Read only** | Read projects and threads. |
| **Supervised** | Also start, message and stop threads. They ask before commands and file changes. |
| **Auto-accept edits** | The same, and file changes need no approval. |
| **Auto** | The same, and threads work without asking, within the agent's own safety checks. |
| **Full access** | Act on any thread, send an agent's commands, and change projects and Agent's defaults. |

A thread the app starts keeps the level as its limit. You cannot raise its permission mode past that limit in Agent either. Below **Full access**, the app can message or change only threads that run within its level, so raising a thread's mode takes it out of the app's reach. No level lets an app approve what an agent asks to do.

Access ends 30 days after the app signs in, even if the app is in use. To end it sooner, or to choose another level, revoke the app under **Clients** and connect it again. A revoked app is refused from its next call.

If a turn is running, an app can leave a message for the thread. It waits above the composer with the app's name, and Agent sends it when the turn ends. Stopping the turn or turning client access off pauses what waits. Choose **Send now** to go on, or remove the message.

An app that repeats a launch or a message with the same `clientRequestId` gets the thread it already started, and the message is not sent twice, even after Agent restarts. An app can force stop a turn only if the agent runs for that thread alone. In a thread of Agent CLI it can only ask the turn to stop. With **Full access** an app can also add, rename, remove and clone projects and change the defaults for new threads. Removing a project takes it off the list and leaves its folder and threads in place.

## Work with threads from a terminal

With Agent running, use its desktop executable from a local terminal. Client access can stay off. The commands reach Agent over a local socket that only your account can open, and they reject SSH sessions.

On Windows, run `ade-tauri.exe` from Agent's folder with the same words. Put `start /wait` before it in the command prompt, or add `| Out-Host` after it in PowerShell, to get the answer before the next prompt. A project's folder can be written with either slash and in any case.

```sh
ade=/Applications/Agent.app/Contents/MacOS/ade-tauri
"$ade" project add ~/work/shop --title "Shop"
"$ade" thread start ~/work/shop "Fix the failing test" --wait
git diff | "$ade" thread start ~/work/shop - --title "Review" --worktree main --provider Codex --wait --json
"$ade" thread send THREAD "Now update the docs"
"$ade" thread show THREAD --messages 5
"$ade" thread configure THREAD --model MODEL --option ID=VALUE
"$ade" thread settle THREAD
"$ade" thread list --project ~/work/shop
"$ade" project rename ~/work/shop "Shop 2"
"$ade" project remove ~/work/shop --force
```

Name a project by its ID or by a path inside its folder. `-` reads the message from standard input. `--worktree` takes the branch the new worktree starts from. `--local` works in the project's folder even when new threads get a worktree by default.

The commands also work on a thread you have not opened since Agent started. `thread configure` without flags shows the thread's agent and options, and starts the agent if it needs to ask it.

`thread send` answers the question a thread waits on. Otherwise it starts a turn, or waits for the one that runs. You can change a thread's model during a turn, but its provider only once the turn ends.

`--wait` ends with the turn and prints the reply. Ctrl+C stops waiting and leaves the turn running. The exit code is 0 when the work is done, 1 when it failed and 2 when the thread waits for you. Add `--json` for machine-readable output. A private thread is not available here.

`thread settle` puts a thread away and `thread unsettle` brings it back. `thread show` names the thread that sent a message when it was not you, with `--json` in `createdBy` and `senderThreadId`.

To get the result as data, name a file with a JSON Schema:

```sh
"$ade" thread start ~/work/shop "Which tests are flaky?" --output-schema flaky.json --wait --json | jq .output
```

The agent hands in data that matches the schema. When it does not match, the agent reads what is wrong and can try again. A turn that ends without a result fails the command. Apps connected over MCP pass `outputSchema` to `agent_thread_launch` or `agent_thread_send` and read `output` from `agent_thread_wait`. `--output-schema` needs an agent that gets Agent's own tools.

## Manage Agent for an organization

An administrator can lock settings and limit what Agent does on a computer. Agent reads one policy at its start, from one of these places:

- **A file only an administrator can write.** `/Library/Application Support/Agent/policy.json` on macOS, `/etc/agent/policy.json` on Linux and `C:\ProgramData\Agent\policy.json` on Windows.
- **Your management tool.** On macOS an MDM profile for the domain `com.rokartur.agent`, on Windows the registry value `Policy` in `HKLM\SOFTWARE\Policies\Rokartur\Agent`, which Group Policy sets. Both hold the same JSON as text.

Agent does not start when both a file and a management tool give it a policy, or when the policy cannot be read, is not valid JSON, names a key twice or has a key Agent does not know. The reason goes to Agent's log, `~/.agents/app/ade.log`, and on macOS and Linux to the terminal it was started from.

```json
{
  "schemaVersion": 1,
  "organization": "Orchard",
  "supportUrl": "https://example.org/agent-help",
  "settings": {
    "keep_awake": { "value": false, "locked": true },
    "resume_on_start": { "value": true, "locked": false }
  },
  "limits": {
    "maxRuntimeMode": "approval-required",
    "clients": ["desktop"]
  }
}
```

A setting with `"locked": true` cannot be changed. Settings shows **Managed by Orchard** next to it with a link to `supportUrl`. With `"locked": false` the value is only a new default.

| Limit | Effect |
| --- | --- |
| `maxRuntimeMode` | The loosest permission mode: `plan`, `approval-required`, `auto-accept-edits`, `auto` or `full-access`. A thread set to start in a looser mode ends in an error and sends no prompt. Program paths, folders, launch arguments and environment variables of providers become read-only, and agents that run in their own terminal do not start. |
| `clients` | Who may use Agent: `desktop` for the window, `local-browser` for clients on this computer's own address, `remote` for clients on an added address or on the local network. An SSH forward arrives on the computer's own address. A client that is no longer allowed is unpaired. |
| `webhookTasks`, `previewTunnel`, `worktreeLayoutCommands`, `linkedEnvironments`, `telemetry` | `false` turns the feature off, whatever the user or a project sets. |
| `mcpGateway` | `false` turns the MCP gateway of Labs off in Agent and in the command line, also where it was on. Agents then sign in to MCP servers themselves. |
| `providers.allowedDrivers` | The provider IDs people may use, such as `["codex", "claudeAgent"]`. |
| `updates.mode`, `updates.allowNightly`, `updates.feedUrl` | `"off"` stops updates and `"auto"` keeps the user from turning them off. `false` removes the Pre-release channel. An HTTPS folder of yours replaces the public release feed. |
| `browserCookieImport` | `false` forbids importing cookies from another browser. |

On Windows any managed policy turns WSL off in Agent: distributions are not listed, added, checked or set up. The policy of Windows does not hold for the agent inside a distribution.

### Host the policy on a web server

Deploy a pointer once, then change the policy by replacing one file on a web server:

1. Make a signing key: `openssl genpkey -algorithm ed25519 -out key.pem`, then `openssl pkey -in key.pem -pubout`. Keep `key.pem` private.
2. Sign the policy and publish the result at an `https` address that needs no sign-in and does not redirect: `policy sign policy.json --key key.pem --url https://it.example.org/agent.jwt > agent.jwt`.
3. Deploy this pointer in any of the places above. It cannot hold `settings` or `limits` of its own. `policy check` on the pointer confirms that the published policy works.

```json
{
  "schemaVersion": 1,
  "organization": "Orchard",
  "remote": {
    "url": "https://it.example.org/agent.jwt",
    "publicKeys": ["-----BEGIN PUBLIC KEY-----\n...\n-----END PUBLIC KEY-----"]
  }
}
```

Agent downloads the policy every time it starts. If it cannot download or use it, it applies the last copy that worked. With no such copy it does not start, so make sure each computer can reach the address the first time.

To start without limits in that case instead, add `"required": false` to `remote`. Do not use this when the policy is a security control: the saved copy, `~/.agents/app/managed-policy.jwt`, is the user's own file, so a user who deletes it and blocks the address gets around the policy. The command line reads the `mcpGateway` limit from that copy too, and checks its signature.

Agent also accepts any earlier policy you signed for the same address. To retire one, sign with a new key and remove the old key from the pointer.

To change the signing key, deploy both public keys in `publicKeys`, publish a policy signed with the new key, then remove the old one. Versions of Agent without remote policies do not start with a pointer, so update Agent first.

### Check a policy

The app's executable checks a policy without opening a window: `policy check <file>` reports what is wrong with it, `policy show` prints the installed one, `policy settings` lists the settings it can hold, `policy sign` signs one for a web server, and `policy templates <dir> --policy <file>` writes an MDM profile and the Group Policy templates. Restart Agent after changing a policy.
