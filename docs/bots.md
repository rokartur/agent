# Bots in the Agent window

A bot is a lasting profile: a name, a role, instructions, memory, tools and access of its own. You talk to it in one lasting chat, with or without a project. Ordinary sessions work as before.

Make the first one with the plus beside **Bots** in the sidebar. Until then your sessions keep their usual order; from then on they are grouped by project. To hide bots, turn them off in **Settings → Bots**: every bot, session and pin stays. Routines that are switched on still run; pause them, or turn on **Read-only bots**, to stop them.

## The sidebar

Bots and sessions share one list. **Unread** above it leaves only the sessions and bots with something new, and counts them.

- The search is at the top. It finds sessions by their title and by the name of their bot, and bots by their name and role.
- **Bots** comes next, with the Inbox, the calendar and a plus. The Inbox counts what waits for you. While bots work, a green count beside it opens Active work.
- Bots without a project follow as faces side by side, then your groups and group conversations.
- Below the line are the projects. Each lists its bots first, then its sessions. A session that belongs to a bot carries the bot's figure. Sessions that a bot has without a project are not listed under **No project**: open them from the bot's page, or find them with the search. Pin one to keep it in the list.

Captains lead wherever they stand. Rest the pointer on a bot for its card: its role, what it asks you, works on or said last, and its conversations.

The count in a face's corner unfolds the bot's conversations, those that need a look first, and a field that gives it a job while you stay where you are. As on the bot's page, nothing may be merged for such a job. A bot without conversations shows the arrow alone, under the pointer or the keys.

To see what every bot says without the pointer, choose **Show bots as → Rows with what they say** in the filter beside **Unread**. A project's bots are always rows.

The dot on a figure is blue for an unread result, amber for a question and red for an error. Work is a green bubble that types, or a green dot on a row, and a face at work glows. The figure shows the same: at work it turns into Agent's mark and flies, with a question it becomes a speech bubble, after an error a puddle. A new result makes it jump and smile, and a paused bot sleeps. At rest it blinks, looks around and follows the pointer with its eyes. With reduced motion it only takes the shape.

Use the plus beside **Bots** to make a bot or a group conversation, or to import from Grok Bot. Drag a bot to a group or a project to move it. Drag a session onto a bot to give it that session; **Undo** at the bottom of the sidebar takes it back. A bot with its own agent account takes the session, with its history, to that account, and the notice names it. Arrow keys walk the bots, and Shift+F10 opens a bot's menu.

## Make a bot

Choose one of 12 figures in 10 colors. Point at one to try it on, or click the large one for another. Until you choose, a role brings its own figure.

A new bot starts from an empty form, or from one of these:

- **Write the profile for me** has an agent fill the form in from a sentence about what the bot should do.
- A role, such as Captain, Builder, Reviewer or Triage.
- A bot kept in the project's repository. It comes without access, an account, an agent command or a permission mode. Read its instructions first: anyone who can change the repository wrote them.

**New bot…** in a project's menu opens the form with that project chosen. **Keep in the repository** on a bot's page writes its profile to `.agents/bots`. Commit the file, and others who work in the project can add the same bot.

## How it works

A name is enough to make a bot. These settings are under **More options** in its form:

| Setting | What it does |
| --- | --- |
| Model, Thinking, Permissions | The agent's own choices, listed by the agent. New sessions of the bot start with them. Full access runs every command without asking |
| New work in a worktree of its own | Work in a repository stays apart from your checkout and from other bots |
| Looks for work on its own | Never, every hour, every 4 hours or every day. See [Work it finds itself](#work-it-finds-itself) |
| Jobs at once | More jobs wait in the queue, scheduled runs too |
| Tokens in 24 hours | The next job waits once the bot's jobs used them. A scheduled run is reported as failed. Direct conversations do not count |
| Dollars in 24 hours | The same, by what the agent says its requests cost. An agent that names no price is not held back |
| System notifications | For everything, only when it needs you or fails, or none. They come while no Agent window is in front, and a click opens the session |

Active work says why a job waits.

## Profiles and access

**What its tools may do** has three settings: nothing beyond the bot's own session, read only, or read and change. You can narrow the tools to sessions, issues, pull requests and CI, or its browser and device.

- **Clone without credentials** copies a profile without its account, access and permission mode. The copy does not look for work on its own.
- **Pause** stops new work. **Archive** also takes the bot off the list and keeps its history.
- **Read-only bots** in Settings → Bots stops all bots from starting anything new or changing anything through their tools, and you from doing it by button. A turn that already runs goes on until it ends or you stop it.
- Jobs and routines that run in the chat or in another existing conversation keep its account and permission mode, which you may have changed there. A new conversation starts with the bot's own.
- An Agent from before bots runs a bot's routine as an ordinary scheduled task, without the bot. Switch the routines off and cancel the runs that still wait before you open the same data with one.

Bots run on agents that speak ACP on this computer. The default is Agent's own CLI, `agent acp`.

## Conversations

Click a bot to open its chat. Each bot has one, and it goes on for as long as the bot does. Your jobs and its routines run there too, one at a time. To start a new chat, archive the old one; moving the bot to another project also starts one.

**Profile** in the bot's menu shows its conversations, work, memory, routines, computer and history.

Some work runs in a session of its own beside the chat: work in a new worktree or in another project, a look for work and what it found, a part that a captain handed on, a question about one of your sessions, and a routine set to an existing conversation. When such work ends, the chat gets a short report with a link, except for looks, parts and group conversations. The bot reads the report with your next message, so it costs no turn.

A long chat does not cost more with each message. Agent's own CLI replaces the older part with a summary before your next message, when the chat is over 100,000 tokens and the prompt cache has expired. The bot then gets its instructions and memory again word for word. Turn this off with **Automatic compaction** in the settings. Other agents compact by their own rules.

In a group conversation, name the bot that should answer with `@name`. It gets the last 30 messages of that group and nothing from the others' private conversations.

The chip in a session's header names the bot it belongs to. Use it to give the session to a bot or take it back. The history stays either way.

### Ask a bot about your own session

Start a message with `@` and the bot's name in any session, also while the session works. The message goes to the bot and not to the session's agent. The bot opens a session of its own in the same folder and may read the one you asked about, whatever its access is. It cannot change or stop that one unless it could before. Its answer appears above the message field. **Use in the message** puts the answer into your draft. Ask the same bot again and it goes on in the conversation it has about this session.

**Give to a bot…** in a session's menu does the same, or hands the session over so the bot goes on in it.

## Memory

The **Memory** tab holds rules, facts, procedures and open points. Each entry names its source and who reads it: this bot, the captain and its team, or every bot in the project. You can correct, delete or undo an entry. A change the bot proposes counts only after you accept it.

**Learn how this was done** in a session's chip asks the bot to write the steps down. You can test the procedure before you save it.

## Captains

A captain splits an order among the bots in its team, waits for them and returns one report with links to their sessions. Work can be handed on once. One order takes at most 16 jobs and 2 million tokens. Past a limit, or when a part fails, the job ends with the reason.

## Routines

The **Calendar** shows a week of runs in the time zone you choose. For each routine you can change the time zone, postpone or skip the next run, pause it, or run it now. A pause keeps the next runs from being made. One that runs already, or waits for its turn, goes on until you cancel it in the routine's runs under **Settings → Scheduled tasks**.

Routines run on this computer while Agent runs. For each one, choose what happens to a time missed while it did not: run once when Agent starts, or leave the run out. The rest of the scheduler is in Settings → Scheduled tasks, webhooks included.

### When something happens

A routine can wait for an event instead of a time. In **New routine** choose **On event**, then the event:

| Event | What it waits for |
| --- | --- |
| Issue opened, Pull request opened | A new one in the project, with all the labels you name and found by your search |
| Checks failed, Checks passed | The checks of an open pull request, once for each commit. GitHub only |
| Pull request merged, Pull request closed | The end of a pull request; closed means without a merge |
| Thread finished, Thread failed, Thread needs you | A thread of the project you choose, or of any project |
| Webhook request | A request to the routine's own address. Turn on **Receive webhooks on this computer** in **Settings → Scheduled tasks** first. Save the routine and open it again to copy the address |

The bot gets your prompt with what happened below it.

- Agent looks at issues and pull requests once a minute while it runs. What was opened, merged or closed while it did not run is found at the next start. What happened before you made the routine, or while it was paused, is left out.
- Anyone who can open an issue or a pull request writes a part of the bot's prompt. That part is marked as untrusted, but think twice before you give such a bot full access, and set a limit on tokens. A bot that pushes a fix for failed checks runs again when they fail on its new commit.
- For a thread, the bot works in the thread's folder and may read the thread. Its answer appears above that thread's message field.
- Threads of the routine's own bot, private threads, threads on another computer and threads that another thread started do not count. Work that began with a thread's event starts no other routine of this kind, and one routine gets at most 20 such runs in an hour.

### Work it finds itself

A bot can look for work on its own. Choose how often under **More options → Looks for work on its own**; a new bot never does. The first look starts when you save.

It goes by its role, instructions and memory, and offers up to three jobs in the Inbox. **Start** runs one, **Not now** drops it. A look that finds nothing makes no message. The looks of a bot are one conversation, so it knows what it offered before. A new one begins when you move the bot to another project, archive the conversation, or work in it when the next look is due.

- A look changes nothing. Its bot tools only read, and its agent works in plan mode, which blocks edits and commands that change something, also for a bot with full access. It makes no worktree: it reads the project's own folder. An agent without a plan mode cannot look for work. The conversation stays in plan mode: choose another mode before you give it work there.
- In the mode **Ask**, the agent asks you for each command and tool of a look. Choose **Auto** or **Full access** for a bot that should look alone.
- It does not look again while it works, or while a suggestion or a failure waits for you.
- Looks count toward its tokens and dollars in 24 hours. Pause the bot or turn on **Read-only bots** to stop them.

**Start what it finds without asking** starts the jobs instead of offering them, at most three a look. Each runs in a session of its own with the bot's permissions, and its result is in the Inbox. What an issue or a page says can lead to such a job, so set a limit on tokens and think twice before you add full access. A merge still waits for your yes.

To have a bot do a known task on a schedule, give it a routine instead.

### Without the window

Two switches in **Settings → Background activity** keep bots and scheduled tasks at work:

- **Keep working after the window closes** hides the window instead of ending Agent. Agent's icon in the menu bar or system tray brings it back. Quitting still ends the work.
- **Start Agent at login** starts it without its window when you log in.

Nothing runs while the computer sleeps or is off. For that, keep the bot on another computer that stays on.

## Issues and pull requests

Open an issue or a pull request and choose **Give to a bot…**. The bot works in a new worktree unless you say otherwise. The page lists the bots on it and leads to their sessions. This does not change the assignees on GitHub.

Merging and approving always need your yes in the Inbox. A yes covers one commit: if the branch moved since, nothing is merged. With **Do not merge** set, which is the default here, the bot cannot even ask.

## A bot's computer

Every bot has a browser profile of its own, on this computer. You can also give it a simulator, an emulator or a phone from Settings → Devices, and no two bots share one. Watch both on the **Computer** tab. **Take over** stops the bot's tools until you hand them back. The bot is refused on password fields, so sign in for it yourself.

A bot has no virtual machine. Its sessions run under your user account, with the agent's own permission rules.

## Import from Grok Bot

Grok Bot documents no export or API, so the import works on files. The import page has a prompt that asks your Grok bot for them: the full transcript, its setup and attachments. You can also point Agent at a folder with several exports or at the copy the Grok Bot app keeps on this computer. That copy is partial and is marked so.

1. **Look inside** shows the messages, dates, attachments and gaps. An export that was cut off never reads as complete.
2. **Import and read** has an agent read the whole history in parts. You can stop and go on later.
3. The preview lists rules, facts, open points and routines with their sources, and what a later message replaced. Accept all or some, then press **Import**: only that makes the bot. Quotes and one-time requests stay in the history.

Routines arrive switched off, and a routine without a time zone asks for one. Passwords, sign-ins and past approvals do not come along. Importing again adds only new messages and keeps your edits. **Undo** removes what the import added and keeps your own changes and the earlier history.
