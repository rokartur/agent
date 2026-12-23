# Working in the Agent window

## Continue a CLI session

Open the command palette with Cmd+K on macOS or Ctrl+K on Windows and Linux. Choose **Open Agent CLI session**, then select the project and conversation. For a live session, the CLI and the window show the same turn. Answer a question in either place. When the answer reaches the other client, its form closes.

Search by name, session ID, folder, or state (`running` or `saved`). Combine terms to narrow the list. Use the up and down arrows to select a result and press Enter to open it.

Use **Ctrl+R** or type `/history` to search previous prompts across sessions. Press Enter to put the selected prompt in the editor. You can edit it before sending. Escape returns to the draft you had before the search. In an empty composer, the up and down arrows recall prompts from the current conversation.

When you use `/compact`, the shared session shows the summary below the divider. The context meter resets to zero until the next request measures the shorter conversation. The session cost stays visible when pricing is available.

Expand **Worked for** to see why auto mode allowed or denied a tool call. A completed foreground agent also reports its status, call count, elapsed time and token usage when available.

For work on another computer, see [Remote sessions](remote-sessions.md).

## Schedule a task

Open **Settings → Scheduled tasks** and choose **New task**. A one-time task uses the local date and time. Recurring schedules follow the clock on the computer running Agent. If Agent is closed when a task is due, it runs once when Agent next opens, even if several intervals passed.

A webhook task runs when a program sends a POST request to its address. Turn on **Receive webhooks on this computer** to start the listener on 127.0.0.1. Keep the address private. **Rotate** invalidates the old address. **Deliveries** shows which requests were accepted, filtered or rejected.

An administrator can set `"webhookTasks": false` in the managed `policy.json` and restart Agent. This prevents the listener from starting and blocks pending webhook runs. Other scheduled tasks keep their schedules. Removing the restriction restores the device preference on the next launch.

## Work with Forgejo issues

Sign in with `gt` on the host named in the Git remote. Open **Issues** to create an issue or update its title, description and labels. Agent reads Markdown templates from `.forgejo/ISSUE_TEMPLATE` and `.gitea/ISSUE_TEMPLATE`. Choose labels that already exist in the repository.

You can comment, react to a comment, close an issue or reopen it. If someone updates the issue while the close prompt is open, Agent asks you to confirm again.

## Link issues from a session

In a trusted local ACP session, an agent can use `link_issue` with a GitHub, GitLab or Forgejo issue URL or a numeric key from the session’s repository. `list_thread_issues` shows linked issues and distinguishes links added by hand from those added by the agent. `unlink_issue` removes the link without changing the issue. These tools are limited to the current session and project. They are unavailable in private, remote and child sessions.

## Watch a pull request

Open the command palette, choose **Show pull requests**, open a pull request and choose **Watch**. Agent links it to the current session. Use **Stop watching** to end the watch. Archiving or settling the session also ends it.

For Forgejo, sign into the repository host with `gt` before opening the list. Agent uses the host in the Git remote. It checks every two minutes, or every 30 seconds while Forgejo checks are running. The watch reports new failures, comments from other people, conflicts and the final merge or closure. A closed pull request ends the watch even when its branch is gone.

An ACP agent in a trusted local project can use `watch_pull_request` and `unwatch_pull_request` with a PR number or URL from that project. The tools only affect the current session. Stopping a watch keeps the link. Private sessions, subagents and remote sessions do not receive these tools.

For GitHub, Agent checks merge queue membership separately from auto-merge. It ignores queue information for a different commit. An unavailable queue response leaves the last known membership unchanged. When GitHub identifies required checks, Agent reports their success even if optional jobs are still running. You still hear about optional failures.

## Choose agents and accounts

New threads run on Agent or Antigravity. A thread started earlier with another agent still opens. To offer every agent again, set `"providers": {"showAll": true}` in `~/.agents/app/settings.json`.

In **Settings → Providers → Agent**, sign in to several subscriptions or save several API keys, and order them. When one account hits its limit, Agent moves to the next. Antigravity keeps its own list of accounts and does the same.

The welcome page signs you in to Antigravity after installing it: open the Google link, paste the code from the page, and Agent starts a test session before it shows **Ready**.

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

## Choose a background for new sessions

An empty session has a dotted picture behind it until its first message. In **Settings → Appearance → New session background**, pick one of the 15 pictures, such as Horizon, Eclipse or Dunes, or **None** for a plain page. The picture takes the text color of your theme and is dimmed behind the prompt. With high contrast on, the page stays plain.

## Read math in replies

In Settings, open Appearance and turn on **Render math**. Agent draws inline and display formulas and fenced math blocks locally. Copy a formula from a reply to get its TeX source. Prices such as $5 and $10 stay in plain text. If a formula cannot be rendered, you can still read its source.

## Read data in replies

Agent renders a closed `ui` code block as a report. A row of values stacks when there is too little space for the columns. For example, a reply can show a progress bar beside a count with this block.

```ui
{"row":[{"stat":42,"label":"Tests passed"},{"progress":0.84,"label":"Complete"}]}
```

A report can also contain Markdown, a timeline, a sparkline or a chart. The first row of a chart names its series. While the block is arriving, you can read the source. If a node is invalid, you can copy the source and read the error below it.

## Check usage

Open **Usage** with Cmd+U on macOS or Ctrl+U on Windows and Linux. Press **C** for cost, **T** for tokens or **L** for limits. In Cost or Tokens, use **[** and **]** to change the period. Choose **Usage access** to allow or stop reading another agent’s local history.

A provider may report a charge without specifying its cache rate. In that case **Cache savings** shows **Unavailable**. If a session log cannot be read during a limits refresh, the previous figures stay visible. Restore access to the log and choose **Retry**.

In **Cost** or **Tokens**, open **Model prices**. Choose a model and enter four prices in USD per million tokens, including zero for a free rate. These rates apply only to requests with no provider charge or catalog price. To group a model under a different ID and use that model’s rates, enter the ID in **Map to** and save the mapping. A mapping replaces the custom price for the original ID. You can remove a mapping later. Prices and mappings stay on this device.

Limit bars show the remaining allowance by default. In **Settings → General**, select **This device** and turn on **Show usage consumed** to show the percentage used. Warnings still depend on how much you have used.

When several accounts report the same subscription window, Usage shows a combined bar above their individual reports. Each account counts once, using its latest report across hosts. ADE matches named logins by provider and account name. Default logins on different hosts stay separate. Each account has equal weight because the reports omit plan capacity. A window that has already reset is left out of the average.

Usage reads the last 92 days of history by default. Set `usageHistoryRetentionDays` in `~/.agents/app/settings.json` to a positive number of whole days or `"unlimited"` and refresh Usage. The selected chart period still applies. Changing this setting leaves the original journals intact.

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

With Agent running on this Mac, run its desktop executable from a local terminal. Each successful command prints one JSON object.

```sh
ade=/Applications/Agent.app/Contents/MacOS/ade-tauri
"$ade" usage limits
"$ade" usage tokens --since 2026-12-01 --until 2026-12-07
"$ade" usage cost --since 2026-12-01 --until 2026-12-07
```

Dates include both endpoints in the app’s local time zone. Each omitted date defaults to today. Select at most 400 days. Use `--base-dir DIR` or set `T3CODE_HOME` to select the running app’s data directory (normally `~/.agents/app`). The flag takes precedence. The command needs the local Unix socket and rejects SSH sessions.

`limits` reads cached observations without contacting providers. Check `accessRequests` before using token and cost totals. You can grant access in **Usage access**. The report itself leaves permissions unchanged. A nonzero `unpricedRecords` count means the cost excludes some requests. Check `cacheSavingsStatus` before treating zero savings as a measured value.

## Rename a conversation

Focus a conversation in the sidebar and press F2. Enter saves the new title. Escape keeps the old one.

For a writable Agent CLI session, open the title menu or right-click the sidebar row and choose **Regenerate title**. Wait for the current turn to finish first. The CLI asks the model for a title based on the first prompt. This leaves the conversation history unchanged. If the model rejects the request, the old title remains. Try again from the menu or enter a name with F2.

To assign a shortcut, bind `thread.regenerateTitle` in `~/.agents/app/keybindings.json`. This command has no default shortcut.

## Open a conversation in a separate window

On desktop, open **Settings → Labs**, acknowledge the warning and turn on **Thread pop-out windows**. Click the conversation title or right-click its sidebar entry and choose **Pop out into window**. You can also find this action in the command palette or assign a shortcut to `thread.popout`.

Choose **Show window** to bring the detached chat to the front without moving it. Use **Return to main window** in the separate window or **Bring back here** in the main window. The separate window saves the draft before returning the conversation. If saving fails, leave that window open and retry after correcting the error. Turning the Labs option off prevents new conversation windows and leaves the return action available.

A terminal can move between windows without restarting its shell. Browser pages stay in the main window. Choose **Return to main window to view browser** to go back to the page.

## Comment on a page

Choose **Pick an element for the message** in the browser toolbar. Click an element to attach its details immediately, or choose **Comment** before clicking to add a note and a screenshot. For a smaller image, choose **Select area** and drag across the part you want to share. Type your comment or use the microphone if dictation is available. **Attach to draft** adds the note and image without sending them. Press Escape to cancel.

When an agent opens a page in the active conversation, the preview floats over it. Use the arrow to move it to the other side or expand it to fill the window. To open future pages in the browser panel instead, turn off **Settings → Browser → Floating browser preview** under **This device**.

## Record a browser tab

Open a page, then choose **More browser actions → Record tab…**. Choose 30 or 60 FPS and the cursor, click and browser shortcut overlays, then select **Start recording**. You can also change these defaults in **Settings → Browser → Tab recording**. The frame rate is a target. Complex pages and slower machines can produce fewer frames.

The recording includes visible page content, including text on the page. It has no audio. The shortcut overlay displays browser commands such as Find and Reload. Click and shortcut overlays start off. Hide sensitive content before recording.

Select **Stop recording** to save a WebM video in Downloads. **Copy path** copies its location and **Show in folder** opens the containing folder. Leaving the active tab also stops capture. ADE limits the video to 1920 × 1080 and stops near 60 MiB. Stopping before the first frame creates no file.

## Choose a browser profile

In **Settings → Browser → Browser profiles**, choose the default for new tabs. To open another profile, click **New panel tab** in the right panel and open the submenu beside **Browser**. Choose **Incognito** for a temporary session. Duplicating a tab keeps its profile. For a separate sign-in, choose a different profile.

To sign out of websites in one profile, open its options in **Settings → Browser → Browser profiles** and choose **Clear cookies and cache**. This affects every tab in that profile. **Remove profile and data** also removes the profile from the list. If the browser used that profile during this run, Agent deletes the remaining files on the next launch.

If a page crashes, Agent tries to reload it up to three times in 30 seconds. After another crash, choose **Reload** to try again. Reloading can discard text you entered on the page.

## Let an agent use a simulator or phone

In **Settings → Devices**, enable **Use devices** to open the panel. To share it with an agent, also enable **Agents can use devices** and start a new session. Turning off access blocks the next call through the device tools.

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

Client access starts off. Open **Settings → Sharing & access** and review the address before turning it on. The listener binds to this computer's loopback interface. To use it from another device, you need a route to the listener such as an SSH forward or an HTTPS proxy you control. Adding an address in Settings tells Agent which name to accept. You still need to set up the route.

Choose **Create link**. Review the permissions, select the address the device will use, then scan the QR code on the device. Keep the link and code private. Each link works once and expires in five minutes. Under **Authorized clients**, revoke a device if it is lost or you want to change its permissions.

### Give a browser terminal access

A terminal can run programs and change files with your operating system privileges, including files outside the project. Only grant this to a browser you control.

1. With client access on, choose **Allow terminal pairing** and confirm.
2. Choose **Create terminal link**. Review the separate grant for reading sessions and running shell commands. Confirm and use the link over HTTPS or loopback.
3. On the device, open a session in a trusted project and choose its terminal. Private sessions and sessions with a permission limit cannot open a device terminal.

Under **Device terminals**, end one shell or all of them. Ending a shell can lose unsaved work. **Turn off terminal access** also cancels unused terminal links and revokes devices paired for terminal access. Ordinary device pairings stay in place.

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

Access ends 30 days after the app signs in, even if the app is in use. To end it sooner, or to choose another level, revoke the app under **Authorized clients** and connect it again. A revoked app is refused from its next call.

If a turn is running, an app can leave a message for the thread. It waits above the composer with the app's name, and Agent sends it when the turn ends. Stopping the turn or turning client access off pauses what waits. Choose **Send now** to go on, or remove the message.

An app that repeats a launch or a message with the same `clientRequestId` gets the thread it already started, and the message is not sent twice, even after Agent restarts. An app can force stop a turn only if the agent runs for that thread alone. In a thread of Agent CLI it can only ask the turn to stop. With **Full access** an app can also add, rename, remove and clone projects and change the defaults for new threads. Removing a project takes it off the list and leaves its folder and threads in place.

## Work with threads from a terminal

With Agent running, use its desktop executable from a local terminal on macOS or Linux. Client access can stay off. The commands need the local Unix socket and reject SSH sessions. On Windows, use Agent's window.

```sh
ade=/Applications/Agent.app/Contents/MacOS/ade-tauri
"$ade" project add ~/work/shop --title "Shop"
"$ade" thread start ~/work/shop "Fix the failing test" --wait
git diff | "$ade" thread start ~/work/shop - --title "Review" --worktree main --provider Codex --wait --json
"$ade" thread send THREAD "Now update the docs"
"$ade" thread show THREAD --messages 5
"$ade" thread configure THREAD --model MODEL --option ID=VALUE
"$ade" thread list --project ~/work/shop
"$ade" project rename ~/work/shop "Shop 2"
"$ade" project remove ~/work/shop --force
```

Name a project by its ID or by a path inside its folder. `-` reads the message from standard input. `--worktree` takes the branch the new worktree starts from.

The commands also work on a thread you have not opened since Agent started. `thread configure` without flags shows the thread's agent and options, and starts the agent if it needs to ask it.

`thread send` answers the question a thread waits on. Otherwise it starts a turn, or waits for the one that runs. You can change a thread's model during a turn, but its provider only once the turn ends.

`--wait` ends with the turn and prints the reply. Ctrl+C stops waiting and leaves the turn running. The exit code is 0 when the work is done, 1 when it failed and 2 when the thread waits for you. Add `--json` for machine-readable output. A private thread is not available here.
