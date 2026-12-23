# Bots compared with Grok Bot

State on 22 December 2026, for issues #689 to #707. The Agent side was run in the built app on macOS. The Grok Bot side was **not** run: the only installation at hand (Grok Bot 1.14.0 for macOS) is signed in to a private account, and running the steps would write to its owner's conversations and spend its usage. Rows marked "no access" rest on Grok's public pages, read that day, and on the form of the files the app keeps on disk. This is not a claim of full parity.

How to read the evidence: `e2e` names a scenario in [`bots.e2e.ts`](../ade/web/e2e/bots.e2e.ts) or, marked `acceptance`, in [`bots-acceptance.e2e.ts`](../ade/web/e2e/bots-acceptance.e2e.ts). Both drive the built app with a scripted ACP agent and a recorded `gh`. A name in code is a Rust test in `ade/core/src/bots*` or `ade/tauri/src/bots*`. On 22 December two orders were also run by hand with a live model through `agent acp`: a bot read issue 689 of this repository from GitHub and gave its exact title, and a captain handed a count to another bot and reported its answer. Nothing was written to GitHub.

## Scenarios

| # | Steps | Expected, after Grok Bot 1.14.0 | Grok Bot side | Agent | Evidence |
| --- | --- | --- | --- | --- | --- |
| 1 | Make a bot, start two conversations, restart | One profile keeps both; it "picks up where it left off" [1] | No access | Works. An ordinary session stays without a bot | e2e "two conversations of a bot" |
| 2 | Ask one of two bots in a group | Several bots fit in a group chat [2] | No access. How mentions behave there is not documented | The named bot alone answers, in the group | e2e "a mention in a group" |
| 3 | Correct a rule, start a session, undo | Bots "learn how your team works" [3]. Undo and sources are not documented | No access | The corrected rule holds and names its source; undo brings the old one back | `a_corrected_memory_names_its_source_and_undo_brings_the_old_one_back` |
| 4 | Hand work to two bots at once | Bots "message each other and trigger each other" [2] | No access | One report with links. A restart starts no part twice | e2e "a captain hands work" |
| 5 | Daily routine in another zone; skip, move, pause, run now | Schedules, an Active switch, a test run and a history of 20 runs [4] | No access | Works. Skipping or moving a single run is not on Grok's page | e2e "the Calendar makes a routine" |
| 6 | Close the app at the time of a run | "Routines run in the cloud while your laptop is closed" [4] | No access | **Differs in part.** The work goes on with the window closed, and Agent can start at login. The computer must be on. A missed run is caught up once or left out | e2e "bots go on once the window is closed", `a_run_missed_while_the_app_was_closed_is_caught_up_once_or_left_out` |
| 7 | Answer a question that stops a job | It checks in "when your approval is needed" [3] | No access | The answer resumes that job alone, once | e2e "a question is answered in the Inbox" |
| 8 | Watch and take over the computer | "Open computer", then "Take control" [5] | No access | Works for the browser profile and the device. **No virtual machine** | e2e "a bot reads and fills a page" |
| 9 | Issue to session, delegation, review; do not merge | It can watch a pull request and open one [2]. Nothing on CI | No access | Works from the issue and back. Nothing merges without a yes for the exact commit | e2e "an issue is given", "a merge needs one yes", "a bot that watches CI"; acceptance "a bot from a Grok Bot export" |
| 10 | Order from Slack, Teams, email or a calendar | Bots "work right in Slack and Teams" [3] | No access | **Not here**, and not planned (#706). A webhook of a scheduled task can start a bot | None |
| 11 | Turn a meeting into tasks | Bots join Meet, Zoom and Teams calls [6] | No access | **Not here**, and not planned (#706). A transcript can be given to a bot by hand | None |
| 12 | Bring over a long conversation with a corrected rule and a schedule | No export or API is documented on the pages read | The export form was made for this import; the app's own copy is partial | Works on the invented samples | acceptance "an import goes on after a restart", `a_cut_export_is_never_complete_and_the_whole_one_fills_it_without_a_repeat` |

[1]: https://docs.grok.com/grok-bot/overview
[2]: https://grok.com/guides/bot/grok-bot-101
[3]: https://grok.com/product/bot
[4]: https://grok.com/help/grok-bot/routines
[5]: https://docs.grok.com/grok-bot/get-started
[6]: https://grok.com/guides/bot/grok-bot-for-admins

The samples are in [`ade/tests/grok-bot`](../ade/tests/grok-bot/README.md): an invented conversation of 160 messages with a rule, its later correction and three schedules, and the same export cut short.

## From an export to a pull request

The acceptance of #707 is one story, run in the built app. A bot is imported from the invented export and gets an issue from the issue's own page. As captain it works in a worktree and hands the change to a second bot, which commits in a worktree of its own, pushes, and opens a draft pull request linked to the job. A third bot reviews it. The captain then watches CI:

| What happens | What the bot does |
| --- | --- |
| The host cannot be reached | Nothing. The watch goes on |
| The checks pass | It comments once. Its try to merge is refused, because the order says not to |
| The branch gets a new revision, and Agent is restarted | Nothing until the new checks pass |
| The new checks pass | It is woken once more and does not repeat its comment |
| The host gives the same answer again | Nothing |
| You stop the watch | The order ends with one result in the Inbox |

Every session opens with its conversation after the restart. No merge was sent and the default branch did not move.

Every rule and routine of the sample is accounted for:

| In the export | After the import |
| --- | --- |
| Report every Monday | Replaced by the later correction |
| Report every Friday | A rule that holds |
| Never merge | A rule that holds, and the bot is given it |
| Capital letters, in a quoted text | Kept in the history only |
| A section on fixes, asked for once | Kept in the history only |
| A public blog, the bot's own idea | Shown as proposed by the bot |
| Screenshots, an unfinished task | Shown as an open task |
| Routine "Friday report" | Restored, switched off |
| Routine "Morning digest", no time zone | Asks for the zone, then restored, switched off |
| Routine "Doorbell", started by an event | Not supported, and said so |

A reading cut off by a quit goes on with the part it stopped at. The same export taken in again adds nothing, reads no message twice and starts no run.

Three faults came to light on the way and were fixed:

- A bot's session in a worktree kept no conversation on disk. After a restart it was empty, its job was called off, and a comment could be posted twice.
- Importing again dropped the time zone you had given a routine.
- A bot could stay shown as working after its turn had ended, when the end came after its job was cancelled.

What else the acceptance goes through: missing rights, work without a repository, a host out of reach, a folder that is gone, private and other bots' sessions that stay unread, and a cancelled order that stays cancelled after a restart (acceptance "a bot without the right").

The bot's computer, integrations and learning are separate. The browser is in row 8, and rules learnt from a correction are in row 3. Outside integrations are not planned.

## The panel

At 295, 257 (the narrowest it gets) and 420 px, as tiles and as rows, with 180 bots, 29 groups, long names and 300 sessions, nothing stands out of the panel, only the bots in sight are drawn, and the keys reach the last one. At 295 px the light and dark themes were looked at too (acceptance "the panel holds many teams"). Menu, keys and read-only are in e2e "keys and the menu reach every bot", dragging in "faces show who works".


The panel does not copy the [reference picture](https://pbs.twimg.com/media/HaEIhOqaMAAHiVV.jpg?name=orig). It started from its measures and was made smaller and simpler:

- Sessions and bots share one list instead of a switch between Chats and Sessions. A project lists its bots before its sessions.
- Every bot without a project is a tile, not captains alone, with a 38 px figure where the picture has 42 px. Captains come first.
- As rows, a choice in the filter, bots are 44 px with 22 px figures, where the picture has 55 px with 28 px. Their second line is what the bot asks, does or said last, not its role.
- Inbox and Calendar are icons beside the heading. The Inbox has a count, and Active work stands beside it with its own while bots work.
- The figures are Agent's own drawings: 12 soft bodies in 10 colors with two eyes. As Grok Bot's do, they change their shape and look with the state. The shapes differ: a bot at work is Agent's mark in flight, a question is a speech bubble and an error a puddle.

## All deviations

- **Nothing runs while the computer is off or asleep, or after you quit Agent.** Grok's routines run in the cloud.
- **No cloud computer.** A bot has its own browser profile and device on this Mac, and its sessions run under your user account. Grok's pages describe one computer that an account's bots share.
- Work on another computer goes through linked environments, not through a bot that lives there.
- Bots run on ACP agents on this computer.
- **No Slack, Teams, email, outside calendar or meetings** (#706). They were built, tested on recorded answers only, taken out again before the first release, and are not planned.
- Auto-merge is refused to bots, because it would merge a commit nobody had approved.
- Cost in dollars is shown only for agents that price their requests.

## Not verified

- Grok Bot's own behaviour, step by step, in the app.
- A real pull request through real CI: in the acceptance the host's answers are recorded, while the worktree, the commit and the push are real. Nor a live model reading a long private export.
- A system notification on the screen. The tests stop where Agent hands it to the system.
- Windows and Linux. A physical phone as a bot's device is left for later.
