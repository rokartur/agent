# Bots in the Agent window

A bot is a lasting profile: a name, a role, instructions, memory, tools and access of its own. It can hold many conversations and jobs, with or without a project. Ordinary sessions work as before.

Turn bots on in **Settings → Labs → Bots**. Turning them off hides the panel and keeps every bot, session and pin.

## The sidebar

Bots and sessions share one list. **Unread** above it leaves only the sessions and bots with something new, and counts them.

- **Inbox**, **Active work** and **Calendar** come first.
- **Captains** are the tiles below them, whatever project they belong to. Bots without a project follow, under their group. A group shows how many bots it has and whether one of them works or needs you.
- Next come the search, your group conversations and the projects. Each project lists its bots first, then its sessions. A session that belongs to a bot carries the bot's figure.

A blue dot marks an unread result and a green bubble marks work. A question or an error takes the place of either. Search finds sessions by their title and by the name of their bot.

Use the plus beside **Captains** to make a bot or a group conversation, or to import from Grok Bot. Drag a bot to a group, a project or the captains to move it. Drag a session onto a bot to give it that session. Arrow keys walk the panel, and Shift+F10 opens a bot's menu.

## Make a bot

A new bot starts from an empty form, or from one of these:

- **Write the profile for me** has an agent fill the form in from a sentence about what the bot should do.
- A role, such as Captain, Builder, Reviewer or Triage.
- A bot kept in the project's repository. It comes without access, an account, an agent command or a permission mode. Read its instructions first: anyone who can change the repository wrote them.

**New bot…** in a project's menu opens the form with that project chosen. **Keep in the repository** on a bot's page writes its profile to `.agents/bots`. Commit the file, and others who work in the project can add the same bot.

## How it works

These settings are in the bot's form:

| Setting | What it does |
| --- | --- |
| Model, Thinking, Permissions | The agent's own choices, listed by the agent. New sessions of the bot start with them. Full access runs every command without asking |
| New work in a worktree of its own | Work in a repository stays apart from your checkout and from other bots |
| Jobs at once | More jobs wait in the queue |
| Tokens in 24 hours | The next job waits once the bot's jobs used them. A scheduled run is reported as failed. Direct conversations do not count |
| Dollars in 24 hours | The same, by what the agent says its requests cost. An agent that names no price is not held back |
| System notifications | For everything, only when it needs you or fails, or none. They come while no Agent window is in front, and a click opens the session |

Active work says why a job waits.

## Profiles and access

**What its tools may do** has three settings: nothing beyond the bot's own session, read only, or read and change. You can narrow the tools to sessions, issues, pull requests and CI, or its browser and device.

- **Clone without credentials** copies a profile without its account, access and permission mode.
- **Pause** stops new work. **Archive** also takes the bot off the list and keeps its history.
- **Read-only bots** in Settings → Labs stops all bots from starting work or changing anything, by tool or by button.

Bots run on agents that speak ACP on this computer. The default is Agent's own CLI, `agent acp`.

### Agents of OpenBot

An agent you keep in the [OpenBot](https://github.com/openbot-hub/openbot) app can be a bot here. It takes sessions, jobs and routines, and stands on a captain's team.

1. In OpenBot, turn on its MCP server and make a key under **Server Settings → MCP access**. Allow it to list agents and to start, follow and stop tasks, and choose the agents it reaches.
2. Keep the key in the keychain or 1Password.
3. Open **Settings → Labs → Bot channels and import → Channels**, enter the reference to the key under **OpenBot**, and connect.
4. Choose **Add as a bot** beside an agent.

The work runs in OpenBot, in that agent's own folder and with the model, tools and rights it has there. It gets none of the bots' tools here, so it cannot be a captain and does not see your sessions. When OpenBot asks you something, the session here says so and goes on after you answer there. Pictures are not sent.

## Conversations

Click a bot to see its conversations, work, memory, routines, computer and history. In a group conversation, name the bot that should answer with `@name`. It gets the last 30 messages of that group and nothing from the others' private conversations.

The chip in a session's header names the bot it belongs to. Use it to give the session to a bot or take it back. The history stays either way.

### Ask a bot about your own session

Start a message with `@` and the bot's name in any session, also while the session works. The message goes to the bot and not to the session's agent. The bot opens a session of its own in the same folder and may read the one you asked about, whatever its access is. Its answer appears above the message field. **Use in the message** puts the answer into your draft. Ask the same bot again and it goes on in the conversation it has about this session.

**Give to a bot…** in a session's menu does the same, or hands the session over so the bot goes on in it.

## Memory

The **Memory** tab holds rules, facts, procedures and open points. Each entry names its source and who reads it: this bot, the captain and its team, or every bot in the project. You can correct, delete or undo an entry. A change the bot proposes counts only after you accept it.

**Learn how this was done** in a session's chip asks the bot to write the steps down. You can test the procedure before you save it.

## Captains

A captain splits an order among the bots in its team, waits for them and returns one report with links to their sessions. Work can be handed on once. One order takes at most 16 jobs and 2 million tokens. Past a limit, or when a part fails, the job ends with the reason.

## Routines

The **Calendar** shows a week of runs in the time zone you choose. For each routine you can change the time zone, postpone or skip the next run, pause it, or run it now.

Routines run on this computer while Agent runs. For each one, choose what happens to a time missed while it did not: run once when Agent starts, or leave the run out. The rest of the scheduler is in Settings → Scheduled tasks, webhooks included.

### Without the window

Two switches in **Settings → Background activity** keep bots, scheduled tasks and channels at work:

- **Keep working after the window closes** hides the window instead of ending Agent. Open Agent again to bring it back. Quitting still ends the work.
- **Start Agent at login** starts it without its window when you log in.

Nothing runs while the computer sleeps or is off. For that, keep the bot on another computer that stays on.

## Issues and pull requests

Open an issue or a pull request and choose **Give to a bot…**. The bot works in a new worktree unless you say otherwise. The page lists the bots on it and leads to their sessions. This does not change the assignees on GitHub.

Merging and approving always need your yes in the Inbox. A yes covers one commit: if the branch moved since, nothing is merged. With **Do not merge** set, which is the default here, the bot cannot even ask.

## A bot's computer

Every bot has a browser profile of its own, on this computer. You can also give it a simulator, an emulator or a phone from Settings → Devices, and no two bots share one. Watch both on the **Computer** tab. **Take over** stops the bot's tools until you hand them back. The bot is refused on password fields, so sign in for it yourself.

A bot has no virtual machine. Its sessions run under your user account, with the agent's own permission rules.

## Channels

Open **Settings → Labs → Bot channels and import**. Agent reads each channel every 30 seconds while it runs.

| Channel | What it needs | Limits |
| --- | --- | --- |
| Slack | A token with `channels:history` (`groups:history` for a private channel) and `chat:write`, and the app in the channel | It reads replies in threads that began in the last week, in up to 30 of them at a time |
| Microsoft Teams | A token with `ChannelMessage.Read.All` and `ChannelMessage.Send` | It reads up to 200 replies under a message |
| Email | IMAP and SMTP hosts and a password | Only senders that pass DMARC count. A message it takes is marked as read |
| Calendar | The calendar's ICS address | Read only. Each time a repeating event comes is an order of its own. A rule it cannot read is named on the card |
| Meetings (Meet, Zoom, Teams) | A folder where the meeting app saves transcripts | The bot does not join the call. Ask everyone in the meeting before you record it |

A reply in the thread of an order goes on in the same session, and needs no word of its own. Only people on the channel's list can give orders. Secrets are references to the keychain or 1Password, never the value. When a service refuses the sign-in, the channel stops until you save it again. **Test** on the channel's card checks the sign-in. To check the whole way, write a message from an account on the list and wait for the answer in the same channel.

## Import from Grok Bot

Grok Bot documents no export or API, so the import works on files. The import page has a prompt that asks your Grok bot for them: the full transcript, its setup and attachments. You can also point Agent at a folder with several exports or at the copy the Grok Bot app keeps on this computer. That copy is partial and is marked so.

1. **Look inside** shows the messages, dates, attachments and gaps. An export that was cut off never reads as complete.
2. **Import and read** has an agent read the whole history in parts. You can stop and go on later.
3. The preview lists rules, facts, open points and routines with their sources, and what a later message replaced. Accept all or some. Quotes and one-time requests stay in the history.

Routines arrive switched off, and a routine without a time zone asks for one. Passwords, sign-ins and past approvals do not come along. Importing again adds only new messages and keeps your edits. **Undo** removes what the import added and keeps your own changes and the earlier history.
