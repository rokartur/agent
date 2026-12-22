# Bots compared with Grok Bot

State on 22 December 2026, for issues #689 to #707. The Agent side was run in the built app on macOS. The Grok Bot side was **not** run: the only installation at hand (Grok Bot 1.14.0 for macOS) is signed in to a private account, and running the steps would write to its owner's conversations and spend its usage. Rows marked "no access" rest on Grok's public pages, read that day, and on the form of the files the app keeps on disk. This is not a claim of full parity.

How to read the evidence: `e2e` names a scenario in [`ade/web/e2e/bots.e2e.ts`](../ade/web/e2e/bots.e2e.ts), which drives the built app with a scripted ACP agent and a recorded `gh`. A name in code is a Rust test in `ade/core/src/bots*` or `ade/tauri/src/bots*`. On 22 December two orders were also run by hand with a live model through `agent acp`: a bot read issue 689 of this repository from GitHub and gave its exact title, and a captain handed a count to another bot and reported its answer. Nothing was written to GitHub. No row was run with a live channel.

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
| 9 | Issue to session, delegation, review; do not merge | It can watch a pull request and open one [2]. Nothing on CI | No access | Works from the issue and back. Nothing merges without a yes for the exact commit | e2e "an issue is given", "a merge needs one yes", "a bot that watches CI", "a bot from a Grok Bot export" |
| 10 | Order from Slack, Teams, email or a calendar | Bots "work right in Slack and Teams" [3] | No access | Built, tested on recorded answers only. No live service was used | `a_slack_order_becomes_one_job_and_its_result_goes_back_once`, `teams_takes_a_new_token_and_reads_what_people_wrote`, `a_mailbox_is_read_from_where_it_was_left`, `a_calendar_gives_each_event_once_and_names_what_it_leaves_out`, `an_answer_in_the_thread_goes_on_in_the_same_session_and_the_bots_own_words_start_nothing`, `a_repeating_event_keeps_its_hour_over_the_change_of_time` |
| 11 | Turn a meeting into tasks | Bots join Meet, Zoom and Teams calls [6] | No access | **Differs.** It reads the transcript file and does not join | `a_transcript_is_read_once_it_is_finished` |
| 12 | Bring over a long conversation with a corrected rule and a schedule | No export or API is documented on the pages read | The export form was made for this import; the app's own copy is partial | Works on the invented samples | e2e "a bot from a Grok Bot export", `a_cut_export_is_never_complete_and_the_whole_one_fills_it_without_a_repeat` |

[1]: https://docs.grok.com/grok-bot/overview
[2]: https://grok.com/guides/bot/grok-bot-101
[3]: https://grok.com/product/bot
[4]: https://grok.com/help/grok-bot/routines
[5]: https://docs.grok.com/grok-bot/get-started
[6]: https://grok.com/guides/bot/grok-bot-for-admins

The samples are in [`ade/tests/grok-bot`](../ade/tests/grok-bot/README.md): an invented conversation of 160 messages with a rule, its later correction and three schedules, and the same export cut short.

## The panel

At 295 px the panel has the measures of the [reference picture](https://pbs.twimg.com/media/HaEIhOqaMAAHiVV.jpg?name=orig): 36 px rows, three tiles of about 82 by 88 px with 42 px figures, and rows of 55 px with 28 px figures. The e2e scenario "the panel is the reference" checks these numbers, both themes and the accessibility rules. Three things differ:

- Sessions and bots share one list instead of a switch between Chats and Sessions. A project lists its bots before its sessions.
- The figures are drawn from 16 shapes and are not the ones in the picture.
- The Agent header stands above the panel.

## Next to OpenBot

[OpenBot](https://github.com/openbot-hub/openbot), an open source app for lasting agents, was compared by its public repository on 21 December 2026. It was not run. Its license is PolyForm Noncommercial, so none of its code is here; Agent talks to it through its documented MCP server.

| | OpenBot | Agent |
| --- | --- | --- |
| Model and thinking level for each bot | Yes | Yes, from the agent's own list, and the permission mode |
| Limits | Tasks at once, a daily budget in dollars | Jobs at once, tokens and dollars in 24 hours, tokens for one order |
| Notifications for each bot | Yes | Yes |
| Start from a description or a template | Yes, with a marketplace | Yes, and from the project's repository. No marketplace |
| Projects | One workspace for each agent | Many bots in a project, or a bot without one. A worktree for each job |
| Ordinary sessions | Not found | `@bot` in any session, with the answer back in it. Sessions can be handed over and taken back |
| Diff, issues, review and CI | No diff or review page found | In the same window, with a yes for one commit before a merge |
| Meetings | Joins the call | Reads the transcript afterwards |
| Agents of the other app | Not found | An OpenBot agent can be a bot here: e2e "an agent of OpenBot" |

## All deviations

- **Nothing runs while the computer is off or asleep, or after you quit Agent.** Grok's routines run in the cloud.
- **No cloud computer.** A bot has its own browser profile and device on this Mac, and its sessions run under your user account. Grok's pages describe one computer that an account's bots share.
- Work on another computer goes through linked environments, not through a bot that lives there.
- Bots run on ACP agents on this computer, or on agents of the OpenBot app.
- Bots do not join calls.
- Auto-merge is refused to bots, because it would merge a commit nobody had approved.
- Cost in dollars is shown only for agents that price their requests.

## Not verified

- Grok Bot's own behaviour, step by step, in the app.
- Live Slack, Teams, mail, calendar and meeting accounts, and the real OpenBot app.
- A real pull request through real CI, and a live model reading a long private export.
- A system notification on the screen. The tests stop where Agent hands it to the system.
- Windows and Linux, and a physical phone as a bot's device.
