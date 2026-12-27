# ADE window test migration

Track the native window tests from [the migration baseline](https://github.com/rokartur/agent/tree/d00a66b69ea114e3c026bf0049353dd513ca01b3/ade/src) against the Playwright suite for [#497](https://github.com/rokartur/agent/issues/497). Each checked row links to the scenario exercising its behavior. Unchecked rows still need a coverage review or a port. Record the reason beside any test retired at cutover.

The window was then rewritten in gpui again, on the same Playwright suite: `ade/web/e2e` drives the native window through `ade --harness`. Links into this tree lead to the scenarios and host tests that stay; a unit test of the React window that was replaced is linked at the last commit of main before the rewrite. `ade/scripts/ade-coverage.py` fails when a linked file of this tree is gone.

## ade/src/keys.rs

- [x] `every_command_has_its_own_id_and_a_default_key_that_parses` — [every default key parses, and no two commands share one where both run](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/keys.test.ts#L89).

## ade/src/main.rs

- [x] [`the_title_menu_renames_the_session_and_the_toggles_hide_the_side_panes`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L585)
- [x] `a_session_switched_from_the_sidebar_gets_unread_when_its_turn_ends_elsewhere` — [the bell lists a turn finished elsewhere, and mark all read clears it from the bell and the activity page](../ade/web/e2e/activity.e2e.ts#L78).
- [x] [`a_fork_from_a_reply_holds_the_events_up_to_it_and_none_after_in_its_own_worktree`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L144)
- [x] `mod_shift_s_opens_a_side_chat_copy_in_the_right_panel_that_reports_to_none` — [the side chat shortcut opens an empty side chat beside the thread](../ade/web/e2e/side-chat-ui.e2e.ts#L1004).
- [x] `a_btw_prompt_goes_to_a_side_chat_and_not_to_the_thread` — [/btw during a turn opens a side chat and leaves the turn running, with nothing queued behind it](../ade/web/e2e/side-chat-ui.e2e.ts#L353).
- [x] `a_subagent_card_opens_its_timeline_in_the_overview_tab` — [AUTO-02 AUTO-03 native subagents and proactive panels ](../ade/web/e2e/native-subagents.e2e.ts#L5).
- [x] `a_child_on_another_agent_reports_its_final_reply_into_its_parents_log` — [AUTO-04 parent controls, archive guard, nesting and review report](../ade/web/e2e/child-sessions.e2e.ts#L7).
- [x] `a_review_childs_findings_arrive_in_the_parent_thread_as_one_card` — [AUTO-04 parent controls, archive guard, nesting and review report](../ade/web/e2e/child-sessions.e2e.ts#L7).
- [x] `a_peer_message_to_a_thread_arrives_there_as_a_prompt_not_from_the_user` — [AUTO-16 a stopped session holds peer messages until the user resumes work](../ade/web/e2e/serve-peers.e2e.ts#L151); [CLI-14: peer messages are queued behind a running turn, labelled as non-user input and preserve the draft](../ade/web/e2e/serve-peers.e2e.ts#L14).
- [x] `a_coordinator_runs_its_crew_in_dependency_order_holds_their_reports_and_a_gate_and_stops_them` — [CLI-15: coordinator waits for the user's answer and dispatches dependent tasks only after reports](../ade/web/e2e/serve-peers.e2e.ts#L52).
- [x] `stopping_a_parent_stops_its_child` — [AUTO-04 parent controls, archive guard, nesting and review report](../ade/web/e2e/child-sessions.e2e.ts#L7).
- [x] `a_notification_click_after_its_session_moved_still_focuses_that_session` — [NTF-05: a click on the system's notification finds the session after a ${change}](../ade/web/e2e/system-notification.e2e.ts#L152).
- [x] `the_bell_lists_a_turn_finished_elsewhere_and_mark_all_read_clears_it_from_the_bell_and_the_activity_page` — [the bell lists a turn finished elsewhere, and mark all read clears it from the bell and the activity page](../ade/web/e2e/activity.e2e.ts#L78).
- [x] `a_waiting_request_posts_needs_you_and_a_muted_project_or_category_posts_nothing` — [NTF-01 NTF-02 NTF-04: mode off leaves the bell and independent in-app alerts, muting keeps the count](../ade/web/e2e/activity.e2e.ts#L578); [notification_channels_are_independent_and_muting_wins](../ade/host/src/os.rs#L181). The body now says "Needs you" and no longer names the command that waits.
- [x] `the_bell_counts_the_sessions_that_need_you_and_its_popover_opens_each` — [the bell opens the oldest and newest waiting sessions and marks the remaining results read](../ade/web/e2e/activity.e2e.ts#L446); [a session opened from the bell stops waiting](../ade/web/e2e/activity.e2e.ts#L114).
- [x] `the_sidebar_footer_opens_one_page_at_a_time` — [NAV-19: footer links and palette replace one page at a time without remounting chat or the terminal](../ade/web/e2e/navigation-pages.e2e.ts#L42).
- [x] `files_dropped_on_a_session_row_open_it_with_them_attached` — [BAR-64 dropping files opens the target draft and skips archived rows](../ade/web/e2e/sidebar-sections.e2e.ts#L324).
- [x] `hovering_a_session_row_shows_its_card` — [BAR-63 session previews share branch checks and never substitute the draft for the last answer](../ade/web/e2e/navigation.e2e.ts#L426).
- [x] [`a_server_started_in_the_worktree_shows_in_the_status_bar_and_as_a_card_in_the_browser`](https://github.com/rokartur/agent/blob/eba5474a5fcea0363835779a68d19d004c5730a8/ade/web/e2e/browser.e2e.ts#L28)
- [x] `a_design_mode_pick_lands_in_the_draft_with_its_selector_and_computed_styles` — [WEB-09 comments on an area or an element stay in the draft](../ade/web/e2e/browser.e2e.ts#L416); [the_note_names_the_page_and_element_and_fences_the_pages_words](../ade/host/src/browser/pick.rs#L158).
- [x] `the_keep_awake_segment_shows_a_running_turn_and_a_click_lets_the_mac_sleep` — [keep awake: the footer button holds the computer awake while a turn runs and lets go with the switch, the turn and the app (OPS-04)](../ade/web/e2e/background.e2e.ts#L254).
- [x] [`the_composer_of_an_empty_session_sits_in_the_middle_until_the_first_prompt`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L97)
- [x] `no_project_opens_a_menu_of_projects_and_a_pick_starts_a_session_there` — [New thread with no thread open asks for the project; Escape starts nothing (WIN-27)](../ade/web/e2e/sidebar-t3.e2e.ts#L240).
- [x] `polish_switches_the_sidebar_and_composer_strings` — [CFG-02 CFG-08 language changes keep the session, draft and localized and English search results](../ade/web/e2e/settings.e2e.ts#L283).
- [x] `triage_starts_a_session_whose_prompt_names_the_log_file` — [triage_in_the_window_makes_a_scratch_session_whose_composer_names_the_playbook](../ade/host/src/diagnostics/tests.rs#L344).
- [x] `a_prompt_link_opens_a_new_session_holding_the_draft_and_sends_nothing` — [CHAT-83: a prompt link opens a new session with the prompt in its draft, sends nothing and leaves the open draft alone](../ade/web/e2e/desktop-links.e2e.ts#L164).
- [x] `the_first_run_pane_starts_a_session_in_the_picked_folder` — [WIN-26 cancelling leaves the welcome page empty and picking a folder starts the first session there](../ade/web/e2e/onboarding.e2e.ts#L642).
- [x] `a_downloaded_release_shows_the_update_pill` — [a download cut short or a release signed by another key is removed, and the installed copy stays as it was](../ade/web/e2e/updates.e2e.ts#L91); [a signed release waits behind Later, then Restart now puts it in place with the version it replaced aside](../ade/web/e2e/updates.e2e.ts#L455).
- [x] `the_first_run_pane_is_the_one_way_to_start` — dropped. WIN-26: the first run is now a page of its own (`#/welcome`, `onboarding.e2e.ts`), so there is no sidebar or panel to hide; the rest measured the gpui button column.
- [x] `an_error_banner_row_shares_the_composers_column` — dropped. CHAT-64: it compared pixel edges of a gpui row and the gpui composer; the error itself is covered by CHAT-62 in `transcript.e2e.ts`.
- [x] `each_new_session_gets_its_own_worktree_in_its_project_and_a_removal_archives_it_without_warming_an_agent` — [BAR-67 New session in a worktree runs the approved setup script in a worktree of its own](../ade/web/e2e/sidebar.e2e.ts#L143); [DIFF-15 DIFF-16: dirty merge stops first, Escape and changed cleanup cancel, discard reports ignored files and opens a fresh thread](../ade/web/e2e/review-actions.e2e.ts#L150).
- [x] `diff_comments_stay_with_their_session_across_a_switch` — [DIFF-07 DIFF-08: voice on removed lines, ranges, session-bound chips, single edit and deletion, sent card](../ade/web/e2e/review-git.e2e.ts#L437).
- [x] `a_worktree_being_set_up_shows_its_step_in_its_row_and_in_the_sidebar_callout` — [BAR-67 New session in a worktree runs the approved setup script in a worktree of its own](../ade/web/e2e/sidebar.e2e.ts#L143).
- [x] `scratch_sessions_get_their_own_folders_and_one_can_become_a_project` — [BAR-14 BAR-15 BAR-16 scratch shortcuts allocate separate folders and discarding a draft leaves its files](../ade/web/e2e/navigation.e2e.ts#L232); [BAR-18 promoting a scratch folder retains both histories and starts new sessions in the project](../ade/web/e2e/navigation.e2e.ts#L303).
- [x] `a_prompt_sent_to_two_more_models_starts_a_session_and_worktree_for_each` — [CHAT-87: Shift-click builds a reversible list and starts a distinct worktree per model on send at ${width}](../ade/web/e2e/serve-worktrees.e2e.ts#L835).
- [x] `the_empty_session_screen_of_a_worktree_session_names_its_project` — [WIN-105: choose an available agent after a failed send without losing the draft, then move the composer below history](../ade/web/e2e/window-input.e2e.ts#L80).
- [x] `the_title_bar_shows_a_renamed_branch_at_once` — [PRJ-08: opt-in branch naming after one turn uses a free name in ${mode} mode](../ade/web/e2e/workspaces.e2e.ts#L625).
- [x] `the_title_bar_drops_the_branch_once_a_refresh_finds_head_detached` — [PRJ-08: opt-in branch naming after one turn uses a free name in ${mode} mode](../ade/web/e2e/workspaces.e2e.ts#L625).
- [x] `a_first_prompt_in_the_main_checkout_moves_the_session_into_a_new_worktree` — [PRJ-13: the first prompt waits for checkout and setup in the original thread (${state})](../ade/web/e2e/workspaces.e2e.ts#L757).
- [x] `a_first_prompt_from_a_lane_moves_its_session_into_a_new_worktree` — [WIN-65: a pristine lane draft goes into the new worktree while chat stays put](../ade/web/e2e/window.e2e.ts#L1222).
- [x] `a_settings_change_reaches_the_thread_and_composer_of_an_open_lane` — [WIN-65: settings from another window reach the open lane thread and composer](../ade/web/e2e/window.e2e.ts#L1262).
- [x] `a_prompt_to_a_held_session_waits_for_the_hold_even_with_its_agent_running` — [PRJ-13: the first prompt waits for checkout and setup in the original thread (${state})](../ade/web/e2e/workspaces.e2e.ts#L757).
- [x] `a_first_prompt_sent_before_the_pickers_read_the_repo_waits_for_them_and_goes_to_a_new_worktree` — [PRJ-13: the first prompt waits for checkout and setup in the original thread (${state})](../ade/web/e2e/workspaces.e2e.ts#L757).
- [x] `open_diff_shows_the_panel_and_jumps_once_the_file_is_listed` — [Open diff shows the file a call changed in the session's changes, or the change it recorded (CHAT-52)](../ade/web/e2e/transcript.e2e.ts#L822); [keeps the recorded change visible until an exact, unambiguous path appears](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/diff-request.test.ts#L14).
- [x] `the_files_tab_takes_the_right_panel_and_open_diff_brings_the_diff_back` — [Open diff shows the file a call changed in the session's changes, or the change it recorded (CHAT-52)](../ade/web/e2e/transcript.e2e.ts#L822).
- [x] `a_new_session_in_a_project_not_shown_starts_in_the_worktree_its_pickers_name` — [PRJ-13: the first prompt waits for checkout and setup in the original thread (${state})](../ade/web/e2e/workspaces.e2e.ts#L757).
- [x] `a_prompt_to_another_model_sent_before_the_pickers_read_the_repo_goes_to_a_new_worktree` — [CHAT-87: early dispatch waits for Git and rejects stale choices without creating extra threads](../ade/web/e2e/serve-worktrees.e2e.ts#L922).
- [x] `the_workspace_and_branch_pickers_open_from_their_shortcuts` — [PRJ-09: explicit GPUI picker bindings take priority over conflicting T3 defaults](../ade/web/e2e/workspaces.e2e.ts#L730).
- [x] `the_workspace_pickers_line_up_with_the_composer_in_a_wide_card` — [PRJ-09: workspace picker and attachment control align on a wide card](../ade/web/e2e/workspaces.e2e.ts#L704).
- [x] `a_new_session_from_the_scratch_group_gets_a_folder_of_its_own` — [BAR-14 BAR-15 BAR-16 scratch shortcuts allocate separate folders and discarding a draft leaves its files](../ade/web/e2e/navigation.e2e.ts#L232).
- [x] `a_render_reads_no_agent_json` — dropped. BAR-63: it counted settings reads in a gpui render pass; a React render cannot read a file, settings arrive over IPC.
- [x] `a_notice_that_leaves_the_branch_as_it_was_runs_no_gh` — [BAR-63 session previews share branch checks and never substitute the draft for the last answer](../ade/web/e2e/navigation.e2e.ts#L426).
- [x] `a_removed_worktree_takes_its_sessions_agent_with_it` — [PRJ-21: removing a checkout closes an idle agent in a nested project](../ade/web/e2e/worktrees.e2e.ts#L316).
- [x] `delete_on_a_session_in_an_ade_worktree_discards_the_worktree_then_deletes_the_session` — [BAR-43: a clean Agent worktree is removed, an unrelated Git checkout survives](../ade/web/e2e/worktrees.e2e.ts#L729).
- [x] `a_thread_moved_to_another_project_runs_there` — [BAR-53 Move to project keeps history and links, leaves files and starts the next turn in the new folder](../ade/web/e2e/sidebar-sections.e2e.ts#L634).
- [x] [`cmd_q_while_a_turn_runs_holds_under_an_overlay_and_a_release_lets_go`](https://github.com/rokartur/agent/blob/f9f7cab0/ade/web/e2e/window.e2e.ts#L314)
- [x] `cmd_q_quits` — [WIN-09: a direct quit saves the selected panel and unsent draft before leaving](../ade/web/e2e/quit.e2e.ts#L28); [WIN-09: the menu quits in all modes including during a turn](../ade/web/e2e/quit.e2e.ts#L47).
- [x] `a_command_rebound_in_keybindings_json_runs_on_the_new_key_and_not_the_old` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [x] `a_binding_written_while_running_moves_the_command_to_the_new_key_and_null_unassigns_it` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [x] `the_tab_commands_step_through_the_panel_tabs_and_back_to_the_recent_one` — [WIN-53: step and return to the recent editor without resetting its scroll or draft](../ade/web/e2e/panel-tabs.e2e.ts#L178).
- [x] `mod_j_narrowed_to_a_status_shows_the_picked_session_on_enter` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [x] `mod_p_finds_a_file_by_a_fuzzy_query_and_enter_opens_it` — [quick open finds a file of the chat's folder and opens it in the files tab's editor](../ade/web/e2e/keys.e2e.ts#L176).
- [x] `mod_shift_j_finds_a_word_in_a_closed_session_and_enter_shows_it` — [NAV-18: session search ignores retired and corrupt entries and opens history without spawning the agent](../ade/web/e2e/keys.e2e.ts#L584).
- [x] `mod_k_runs_the_command_typed_into_it` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [x] `the_shortcut_sheet_lists_every_command_with_its_key` — [a row for every default key and every command with none, in T3 Code's words and labels](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/keys-settings-model.test.ts#L30).
- [x] `f6_walks_focus_through_the_sidebar_thread_composer_and_right_panel_and_the_sidebar_opens_a_session_by_keys` — [NAV-01 NAV-02: focus cycles through visible areas and restores the last control](../ade/web/e2e/keys.e2e.ts#L73).
- [x] `the_shown_sessions_turn_status_reaches_the_window_title_and_the_screen_reader` — [NAV-04 NAV-05: title, progress, approval and spoken tool detail follow the active turn in zen](../ade/web/e2e/serve.e2e.ts#L146).
- [x] `hovering_the_chat_tab_title_shows_its_sessions_card` — [BAR-63 the chat tab and a second lane preview their own replies](../ade/web/e2e/window.e2e.ts#L1357).
- [x] `a_split_layout_comes_back_in_a_window_opened_on_the_same_store` — [WIN-56: GPUI center and all three docks survive a change of active tab and a restart](../ade/web/e2e/window.e2e.ts#L1025).
- [x] `a_popped_out_chat_comes_back_to_the_main_window_with_its_draft_when_its_window_closes` — [WIN-59: closing the window immediately after an edit retains the draft](../ade/web/e2e/window.e2e.ts#L935); [WIN-59 returning a chat keeps its terminal process and working directory](../ade/web/e2e/window.e2e.ts#L988).
- [x] [`a_layout_saved_while_the_chat_is_popped_out_has_the_chat_in_the_center_after_a_restart`](https://github.com/rokartur/agent/blob/f9f7cab0/ade/web/e2e/window.e2e.ts#L99)
- [x] `open_in_new_lane_from_the_sidebar_shows_the_session_beside_the_chat_which_keeps_its_own_session_diff_and_title` — [WIN-62/63/64: sidebar opens one lane, refocuses either composer and keeps the draft after restart and close](../ade/web/e2e/window.e2e.ts#L1087).
- [x] `opening_a_session_the_chat_or_a_lane_already_shows_focuses_it_instead_of_a_second_lane` — [WIN-62/63/64: sidebar opens one lane, refocuses either composer and keeps the draft after restart and close](../ade/web/e2e/window.e2e.ts#L1087).
- [x] [`a_lane_comes_back_after_a_restart_with_its_session`](https://github.com/rokartur/agent/blob/f9f7cab0/ade/web/e2e/window.e2e.ts#L57)
- [x] `sent_next_and_sent_new_from_a_lanes_composer_show_the_next_session_in_that_lane` — [WIN-65: send next and send new use the lane, leaving the main conversation in place](../ade/web/e2e/window.e2e.ts#L1170).
- [x] `a_lanes_tab_has_the_plus_menu_and_a_context_menu_that_copies_its_session_id_and_closes_the_others` — [WIN-66: a lane can copy its ID, close peers and close itself without stopping a running turn](../ade/web/e2e/window.e2e.ts#L1138); [WIN-66: the lane plus menu opens a terminal owned by that lane](../ade/web/e2e/window.e2e.ts#L1290).
- [x] `close_tab_closes_the_focused_lane` — [WIN-66: a lane can copy its ID, close peers and close itself without stopping a running turn](../ade/web/e2e/window.e2e.ts#L1138).
- [x] `the_terminal_drawer_follows_the_shown_sessions_worktree` — [TERM-01: reopening the drawer follows the worktree and background output cannot steal the active shell](../ade/web/e2e/terminal-tabs.e2e.ts#L273).
- [x] `new_terminal_in_a_panes_plus_menu_opens_a_terminal_tab` — [TERM-02: split both ways, copy the terminal ID, split off a tab and confirm Close others](../ade/web/e2e/terminal-tabs.e2e.ts#L44).
- [x] `the_thread_details_show_the_sessions_folder_and_branch` — [every thread runs on Agent: one model picker with Antigravity's models, and the account's limits only in the card](../ade/web/e2e/serve-harness.e2e.ts#L22).

## ade/src/session.rs

- [x] `a_session_waiting_on_checks_gets_one_prompt_with_the_failing_check_and_none_when_ignored` — [a failing check wakes the session that asked once, and Stop ends the watch for good](../ade/web/e2e/forge-watch.e2e.ts#L121); [AUTO-12: ${checks} for a failed check starts no turn](../ade/web/e2e/forge-watch.e2e.ts#L283).
- [x] `a_background_command_that_exits_after_the_turn_wakes_the_session_with_its_last_lines` — [AUTO-12: an ACP command wakes only its owning session · ](../ade/web/e2e/command-wake.e2e.ts#L8).
- [x] `after_two_sessions_push_one_branch_only_the_last_gets_its_review` — [AUTO-13: only the last of two sessions pushing a branch receives its review](../ade/web/e2e/forge-watch.e2e.ts#L241).
- [x] `a_child_never_runs_looser_than_its_parent_and_is_one_generation_deep` — [AUTO-04 parent controls, archive guard, nesting and review report](../ade/web/e2e/child-sessions.e2e.ts#L7); [delegated_permissions_are_bounded_by_parent_snapshot_live_mode_and_policy](../ade/host/src/ipc/children.rs#L196).
- [x] `a_policy_that_caps_the_mode_at_ask_hides_full_access_and_fails_a_start_in_it` — [a session set to start in full access under a limit of ask ends in an error before any prompt](../ade/web/e2e/managed-policy.e2e.ts#L464).
- [x] `a_rewind_retires_rows_that_stay_retired_after_a_reopen_while_the_log_keeps_them` — [rewind to here retires that prompt and all after it and drafts it; copy takes the reply](../ade/web/e2e/thread.e2e.ts#L179); [NAV-18: session search ignores retired and corrupt entries and opens history without spawning the agent](../ade/web/e2e/keys.e2e.ts#L584).
- [x] `a_handoff_of_a_200000_token_thread_sends_at_most_16000_tokens` — [portable_history_prioritizes_the_request_and_recent_partial_output](../ade/core/src/event.rs#L717); [CMD-28: restart through the command palette and a non-native fork both use the operator cap](../ade/web/e2e/portable-handoff.e2e.ts#L83). The 16,000 default stays in `event.rs`, and the operator can now cap it.
- [x] `an_at_thread_attaches_that_threads_transcript` — [CHAT-26: selecting and dropping the same thread sends its context once](../ade/web/e2e/side-chat.e2e.ts#L581).
- [x] `a_turn_left_open_by_a_crash_ends_as_aborted` — [AGT-43: a local close cancels the pending permission and awaits process exit after crash recovery](../ade/web/e2e/agent-lifecycle.e2e.ts#L503).
- [x] `close_cancels_open_requests_and_its_handle_ends_with_the_agent` — [AGT-43: a local close cancels the pending permission and awaits process exit after crash recovery](../ade/web/e2e/agent-lifecycle.e2e.ts#L503).
- [x] `an_imported_claude_session_resumes_its_agent_by_the_files_session_id` — [WIN-38 imported prompts keep their order and the next turn resumes each provider's original id](../ade/web/e2e/onboarding.e2e.ts#L517).
- [x] `two_sessions_under_two_accounts_each_start_their_agent_in_its_own_config_directory` — [AGT-40/41/46: isolate two Claude accounts and refuse switching during a turn](../ade/web/e2e/agent-lifecycle.e2e.ts#L168).
- [x] `a_new_session_takes_the_account_its_agent_picks_and_its_agent_gets_the_mcp_servers` — [CMD-52: a new provider session uses its chosen account and a pin changes only that session](../ade/web/e2e/serve-account-choice.e2e.ts#L4); [CMD-38: MCP settings apply to each subsequent ACP session/new](../ade/web/e2e/cli-mcp-launch.e2e.ts#L5).
- [x] `a_hibernated_session_releases_its_agent_and_resumes_the_same_agent_session` — [AGT-42: retire only the hidden idle process and resume its native session](../ade/web/e2e/agent-lifecycle.e2e.ts#L455).
- [x] `a_claude_code_session_that_exits_in_its_terminal_restarts_and_resumes_in_chat_with_the_same_agent_session` — [AGT-38/39 terminal agents share no PTY, finish in background and replay only Claude](../ade/web/e2e/agent-terminal.e2e.ts#L47).
- [x] `an_agent_picked_while_the_warm_one_starts_gets_none_of_its_events` — [AGT-35/37: switch an agent during warm-up, reject its late events and discard the draft](../ade/web/e2e/agent-lifecycle.e2e.ts#L139).
- [x] `the_first_turn_names_the_branch_of_the_sessions_worktree` — [PRJ-08: opt-in branch naming after one turn uses a free name in ${mode} mode](../ade/web/e2e/workspaces.e2e.ts#L625).
- [x] `a_side_turn_turns_down_a_permission_request_and_ends_at_its_deadline` — [side_turn_declines_permission_and_stops_at_its_deadline](../ade/core/src/agents/mod.rs#L707).
- [x] `a_side_turn_of_a_terminal_agent_starts_no_second_tui` — [side_turn_refuses_terminal_agents_before_starting_a_second_pty](../ade/core/src/agents/mod.rs#L699).
- [x] `a_terminal_agent_shows_its_tui_working_and_a_finished_turn_while_hidden_as_unread` — [AGT-38/39 terminal agents share no PTY, finish in background and replay only Claude](../ade/web/e2e/agent-terminal.e2e.ts#L47).

## ade/src/ui/composer.rs

- [x] `a_stashed_draft_comes_back_and_an_archived_session_is_read_only` — [CHAT-09: stashed files return with the draft and can be reattached or removed after restart](../ade/web/e2e/thread.e2e.ts#L1122); [CHAT-64 BAR-41 archived sessions reject changes until restored from Settings](../ade/web/e2e/sidebar-sections.e2e.ts#L457).
- [x] `a_session_on_an_unreachable_computer_is_read_only_until_it_is_back` — [CHAT-64: the open window resumes from its own cursor and receives a permission requested while offline](../ade/web/e2e/serve.e2e.ts#L302).
- [x] `a_secret_answer_is_masked_and_never_written_to_the_log` — [CHAT-44 SES-06: a wrong answer is named, a secret is neither shown nor stored, and a consent is never preset](../ade/web/e2e/question.e2e.ts#L238).
- [x] `dictation_shows_its_pill_while_recording_and_fills_the_draft` — [CMD-20: automatic, hold and toggle respect release, repeats and the active draft](../ade/web/e2e/dictation.e2e.ts#L242).
- [x] `clicking_the_context_meter_opens_its_details` — [/context counts an empty session, waits for tool results and matches the composer's context meter](../ade/web/e2e/serve-commands.e2e.ts#L713).
- [x] `a_recorded_codex_rate_limit_shows_its_use_and_reset_by_the_context_meter` — [CHAT-81 CHAT-82: recorded limits beside the context ring and live detail rows, without empty placeholders](../ade/web/e2e/thread-details.e2e.ts#L169).
- [x] `icon_buttons_are_control_small_square_and_labeled_buttons_control_high` — [CHAT-11: the compact menu keeps all three picker shortcuts and target sizes](../ade/web/e2e/thread.e2e.ts#L1232).
- [x] `a_narrow_composer_folds_its_pickers_into_one_menu` — [the pickers fold below 620 px of composer, and not before the composer was measured](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/composer-layout.test.ts#L40); [CHAT-11: the compact menu keeps all three picker shortcuts and target sizes](../ade/web/e2e/thread.e2e.ts#L1232).
- [x] `the_model_picker_sits_by_the_send_button_and_holds_the_mode_and_the_agent` — dropped. CMD-10, CHAT-11: the composer follows T3 Code and shows model, effort and mode as separate pickers, folded into one menu below 620 px.
- [x] `picking_a_file_from_the_at_menu_leaves_a_chip` — [CHAT-25: the composer's / and $ menus insert the agent's commands and skills, and @ its folder's files](../ade/web/e2e/thread.e2e.ts#L567).
- [x] `picking_a_pull_request_from_the_at_menu_attaches_its_title_body_and_diff` — [CHAT-28: # ranks linked PRs, finds a number or title, and sends the selected document once](../ade/web/e2e/serve-pr-mentions.e2e.ts#L28).
- [x] `a_hidden_skill_is_left_out_of_the_slash_and_dollar_menus` — [CHAT-23 and CHAT-24: slash visibility, hidden skills and intact local skill expansion](../ade/web/e2e/thread.e2e.ts#L1193).
- [x] `a_prompt_sent_during_a_turn_queues_and_goes_when_the_turn_ends_unless_stopped` — [the next one goes when the agent is idle, one at a time](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/composer-queue.test.ts#L29); [Stop holds the queue until Resume](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/composer-queue.test.ts#L38); [CHAT-19: Stop during cold launch holds the next prompt until Resume](../ade/web/e2e/thread.e2e.ts#L412).
- [x] `picking_an_agent_before_the_first_prompt_replaces_the_warm_one` — [AGT-35/37: switch an agent during warm-up, reject its late events and discard the draft](../ade/web/e2e/agent-lifecycle.e2e.ts#L139).

## ade/src/ui/diff.rs

- [x] `a_folder_outside_any_repository_shows_no_error` — [DIFF-01: no repository is an ordinary empty state, and Mod+D toggles it](../ade/web/e2e/review-git.e2e.ts#L193).
- [x] `the_pane_lists_the_worktrees_changes_and_marks_the_agents_lines` — [only_the_file_written_through_acp_carries_the_agent_mark](../ade/core/src/review.rs#L361).
- [x] `nothing_is_merged_discarded_or_sent_while_the_agents_turn_runs` — [DIFF-15: live turns in this and another session block removal](../ade/web/e2e/review-actions.e2e.ts#L205). Sending comments during a turn is no longer blocked; a send that fails keeps them.
- [x] `a_dirty_merge_is_refused_before_the_cleanup_script_is_asked_about` — [DIFF-15 DIFF-16: dirty merge stops first, Escape and changed cleanup cancel, discard reports ignored files and opens a fresh thread](../ade/web/e2e/review-actions.e2e.ts#L150).
- [x] `a_discard_asks_first_when_it_would_delete_ignored_files` — [DIFF-15 DIFF-16: dirty merge stops first, Escape and changed cleanup cancel, discard reports ignored files and opens a fresh thread](../ade/web/e2e/review-actions.e2e.ts#L150).
- [x] `escape_on_the_cleanup_question_cancels_the_discard` — [DIFF-15 DIFF-16: dirty merge stops first, Escape and changed cleanup cancel, discard reports ignored files and opens a fresh thread](../ade/web/e2e/review-actions.e2e.ts#L150).
- [x] `a_failed_approval_shows_in_the_pane` — [a_discard_stops_when_its_approval_cannot_be_saved](../ade/core/src/workspace.rs#L1774).
- [x] `refreshes_asked_for_during_a_read_run_once_after_it_and_an_action_stays_guarded` — [combines updates during a read into one follow-up, and drops it when the session closes](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/diff-request.test.ts#L24).
- [x] `comments_live_on_the_session_and_keep_the_side_they_were_made_on` — [DIFF-07 DIFF-08: voice on removed lines, ranges, session-bound chips, single edit and deletion, sent card](../ade/web/e2e/review-git.e2e.ts#L437).
- [x] `a_session_moved_to_another_folder_shows_its_changes` — [DIFF-05: moving a thread replaces the open diff with the destination checkout](../ade/web/e2e/review-git.e2e.ts#L552).
- [x] `a_worktree_another_sessions_turn_runs_in_is_not_discarded_but_a_stale_index_flag_does_not_block` — [DIFF-15: live turns in this and another session block removal](../ade/web/e2e/review-actions.e2e.ts#L205).
- [x] `write_fills_the_commit_message_from_a_side_turn` — [DIFF-11 DIFF-13: invalid writer fails closed, Write previews the draft and blank submit generates a commit](../ade/web/e2e/review-actions.e2e.ts#L87).
- [x] `create_pr_sends_the_title_and_body_the_side_turn_wrote_to_gh` — [DIFF-11 DIFF-13: draft and ready PRs against a local bare remote and recorded gh, without a template](../ade/web/e2e/review-actions.e2e.ts#L298).
- [x] `the_tree_lists_each_changed_file_under_its_folder_with_status_and_line_counts` — [DIFF-02: unresolved merge, nested changes and +/- totals survive the conflict](../ade/web/e2e/review-git.e2e.ts#L354).
- [x] `a_merge_conflict_marks_the_conflicted_files_in_the_tree` — [DIFF-02: unresolved merge, nested changes and +/- totals survive the conflict](../ade/web/e2e/review-git.e2e.ts#L354).
- [x] `a_picked_base_leaves_out_what_it_already_has_and_a_detached_head_shows_a_badge` — [DIFF-01 DIFF-02: compare detached HEAD with selected bases, checkout and up to 100 commits](../ade/web/e2e/review-git.e2e.ts#L206).
- [x] `find_in_the_diff_counts_matches_in_either_case_and_steps_through_them` — [summarizeFiles, isTestFile, and findDiffMatches work on edge cases](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/review-model.test.ts#L192); [DIFF-01 DIFF-04: only the selected turn's paths survive an outside merge, and a collapsed match opens](../ade/web/e2e/review-git.e2e.ts#L506).
- [x] `a_narrow_pane_keeps_the_summary_beside_send_comments_and_the_find_counter_at_its_width` — dropped. DIFF-04: it fixed gpui widths at 400 px; the web toolbar wraps by design (`flex-wrap` in `ade/web/src/diff-tab.tsx`).
- [x] `a_file_ticked_in_the_pane_is_staged` — [DIFF-09: stage and unstage a file, confirm discard and commit all remaining changes](../ade/web/e2e/review-actions.e2e.ts#L265).
- [x] `commit_all_empties_the_message_once_the_commit_is_made` — [DIFF-09: stage and unstage a file, confirm discard and commit all remaining changes](../ade/web/e2e/review-actions.e2e.ts#L265).

## ade/src/ui/editor.rs

- [x] `the_status_line_names_the_cursor_line_s_author` — [test in #615](https://github.com/rokartur/agent/blob/6bc869f/ade/web/e2e/window.e2e.ts)
- [x] `an_edit_is_saved_after_a_pause` — [The files tab opens a file…](../ade/web/e2e/window.e2e.ts)
- [x] `a_file_changed_on_disk_under_unsaved_edits_loses_neither_side` — [The files tab opens a file…](../ade/web/e2e/window.e2e.ts)
- [x] `a_clean_editor_takes_the_disk_s_change` — [The files tab opens a file…](../ade/web/e2e/window.e2e.ts)
- [x] `a_markdown_file_opens_as_a_preview_and_its_comment_joins_the_diff_s` — [a Markdown block and a changed line join the same uncommitted review without changing the file](../ade/web/e2e/file-comments.e2e.ts#L39).

## ade/src/ui/files.rs

- [x] `a_files_view_lists_nothing_until_its_tab_asks` — [the project file list stays lazy until the Files tab needs the repository](../ade/web/e2e/local-preview.e2e.ts#L26).
- [x] `a_file_written_on_disk_shows_in_the_tree_with_its_git_status` — [the tree shows Git status and breadcrumbs, Markdown search and source, and TSV columns](../ade/web/e2e/local-preview.e2e.ts#L539).
- [x] `removing_the_watched_folder_closes_the_watcher_cleanly` — [test in #615](https://github.com/rokartur/agent/blob/6bc869f/ade/core/src/file_watch.rs)

## ade/src/ui/forge.rs

- [x] [`with_a_fake_gh_the_pull_request_page_lists_the_checks_and_the_merge_menu_names_the_blocking_reason`](https://github.com/rokartur/agent/blob/6967cd80fbf54c6654d4bf73cd64f6bae661914c/ade/web/e2e/forge.e2e.ts#L66)
- [x] [`a_fake_side_turn_with_three_stops_steps_the_diff_to_each_file_and_line`](https://github.com/rokartur/agent/blob/6967cd80fbf54c6654d4bf73cd64f6bae661914c/ade/web/e2e/forge.e2e.ts#L93)
- [x] [`linking_an_issue_to_a_session_stores_the_link_in_the_index`](https://github.com/rokartur/agent/blob/6967cd80fbf54c6654d4bf73cd64f6bae661914c/ade/web/e2e/forge.e2e.ts#L119)

## ade/src/ui/mod.rs

- [x] `the_items_keep_their_sizes_names_and_roles` — [NAV-07: heading controls keep their size and show a focus ring only for keyboard navigation in both themes](../ade/web/e2e/accessibility.e2e.ts#L55).

## ade/src/ui/model_picker.rs

- [x] `picking_another_agents_model_before_the_first_prompt_runs_that_agent_on_that_model` — [CHAT-88: choose another provider and model, prior prompt=](../ade/web/e2e/thread-process.e2e.ts#L153).
- [x] `the_bottom_row_sets_the_agents_speed_and_its_switch` — [CHAT-11: the compact menu keeps all three picker shortcuts and target sizes](../ade/web/e2e/thread.e2e.ts#L1232); [CMD-17: the Responses speed picker maps each choice to a service tier and disappears on a standard model](../ade/web/e2e/serve-speed.e2e.ts#L8).
- [x] `the_star_the_row_menu_and_cmd_d_change_the_favorites_the_star_column_lists` — [CHAT-86: star, shortcut, order and visibility in the active model picker](../ade/web/e2e/serve-model-preferences.e2e.ts#L6).
- [x] `after_the_first_prompt_the_menu_hands_the_thread_to_another_agent` — [CHAT-88: choose another provider and model, prior prompt=](../ade/web/e2e/thread-process.e2e.ts#L153).
- [x] `the_trigger_reads_model_and_effort_and_cmd_digit_picks_a_model` — [CMD-10: the shortcut toggles the provider picker and jumps within the filtered models](../ade/web/e2e/serve-model-keys.e2e.ts#L282).

## ade/src/ui/projects.rs

- [x] `an_added_project_is_listed_without_a_session_and_its_override_wins_over_agent_json` — [an added project is listed without a session, and its override wins over agent.json until emptied](../ade/web/e2e/projects.e2e.ts#L12).
- [x] `leaving_a_field_unchanged_writes_no_project_record` — [PRJ-04: project defaults override user and repository settings and an untouched form writes no record](../ade/web/e2e/projects.e2e.ts#L77).
- [x] `an_unset_field_shows_the_value_it_inherits_and_where_from` — [PRJ-04: project defaults override user and repository settings and an untouched form writes no record](../ade/web/e2e/projects.e2e.ts#L77).

## ade/src/ui/settings.rs

- [x] `a_key_set_at_project_scope_is_marked_as_overriding_settings_json` — [CFG-04: a project's value is saved for its checkouts alone, is marked as an override and can be reset](../ade/web/e2e/settings-scope.e2e.ts#L223).
- [x] `the_pages_come_from_the_settings_schema_with_enum_choices` — [CFG-01 keyboard navigation covers every settings section, generated fields and the narrow rail](../ade/web/e2e/settings.e2e.ts#L208).
- [x] `the_recorder_binds_the_next_key_press_and_escape_cancels` — [the shortcut sheet records a new key into keybindings.json, and Reset goes back to the default](../ade/web/e2e/keys.e2e.ts#L23); [the shortcut sheet stops recording on Escape and stays open, and Backspace records nothing](../ade/web/e2e/keys.e2e.ts#L440).

## ade/src/ui/sidebar.rs

- [x] `agent_status_from_a_sessions_worktree_shows_on_its_row` — [agent_status_from_a_sessions_worktree_shows_on_its_row](../ade/core/src/sidebar.rs#L738); [CLI-13: status follows the working directory, including nested worktrees](../ade/web/e2e/terminal-activity.e2e.ts#L8).
- [x] `a_child_is_listed_under_its_parent_and_folds_away` — [a_child_is_listed_under_its_parent_and_folds_away](../ade/core/src/sidebar.rs#L748).
- [x] `a_coordinator_lists_only_the_crew_that_needs_you_until_its_crew_is_shown` — [a_coordinator_lists_only_the_crew_that_needs_you_until_its_crew_is_shown](../ade/core/src/sidebar.rs#L846).
- [x] `a_drop_reorders_drafts_come_first_and_a_hidden_project_leaves_the_list` — [a_drop_reorders_drafts_come_first_and_a_hidden_project_leaves_the_list](../ade/core/src/sidebar.rs#L897).
- [x] `a_hover_card_shows_the_pull_request_the_configured_gh_reports` — [a_hover_card_shows_the_pull_request_the_configured_gh_reports](../ade/core/src/sidebar.rs#L1011).
- [x] `an_untitled_session_is_named_in_the_callout_as_in_its_row` — [an_untitled_session_is_named_in_the_callout_as_in_its_row](../ade/core/src/sidebar.rs#L1024).
- [x] `a_session_whose_folder_was_gone_at_start_shows_in_the_callout_unopened` — [a_session_whose_folder_was_gone_at_start_shows_in_the_callout_unopened](../ade/core/src/sidebar.rs#L1032).
- [x] `three_picked_sessions_archive_with_one_action_and_one_undo_restores_all_three` — [three picked sessions archive…](../ade/web/e2e/sidebar.e2e.ts)
- [x] `the_chips_filter_the_list_by_status_agent_and_project` — [the_chips_filter_the_list_by_status_agent_and_project](../ade/core/src/sidebar.rs#L1061); [a click on a row shows its session in the chat, and the chips filter the list](../ade/web/e2e/sidebar.e2e.ts#L64).

## ade/src/ui/surface.rs

- [x] `hide_saves_the_draft_and_the_next_surface_of_the_session_shows_it` — [WIN-62/63/64: sidebar opens one lane, refocuses either composer and keeps the draft after restart and close](../ade/web/e2e/window.e2e.ts#L1087).

## ade/src/ui/term.rs

- [x] `output_redraws_the_tab_strip_only_when_a_title_changes` — [TERM-09: ordinary output leaves the title alone until the shell sends a new title](../ade/web/e2e/terminal-tabs.e2e.ts#L190).
- [x] `a_folders_first_terminals_are_the_default_tabs_of_agent_json` — [TERM-08: agent.json offers default tabs in order and never runs an unreviewed command](../ade/web/e2e/terminal-tabs.e2e.ts#L242).
- [x] `a_terminal_of_another_worktree_does_not_wake_the_terminals` — [TERM-01: reopening the drawer follows the worktree and background output cannot steal the active shell](../ade/web/e2e/terminal-tabs.e2e.ts#L273).
- [x] `a_tab_dropped_on_a_panes_edge_splits_it_and_both_tabs_keep_their_state` — [WIN-54: split down and drag to the edge preserve both editors](../ade/web/e2e/panel-tabs.e2e.ts#L207); [TERM-02: split both ways, copy the terminal ID, split off a tab and confirm Close others](../ade/web/e2e/terminal-tabs.e2e.ts#L44).
- [x] `hovering_a_terminal_tab_shows_its_working_directory` — [TERM-08: OSC 7 updates the folder on hover and Ctrl+~ floats the same PTY](../ade/web/e2e/terminal-tabs.e2e.ts#L215).
- [x] `closing_a_tab_with_a_running_terminal_asks_first` — [An ended shell says how…](../ade/web/e2e/window.e2e.ts)
- [x] `a_terminal_tabs_context_menu_copies_its_id_splits_it_and_closes_the_others` — [TERM-02: split both ways, copy the terminal ID, split off a tab and confirm Close others](../ade/web/e2e/terminal-tabs.e2e.ts#L44).
- [x] `text_from_an_input_method_and_a_dead_key_reaches_the_program_as_utf8` — [Vim receives the committed composition before the next insertion and Escape](../ade/web/e2e/terminal-ime.e2e.ts#L5).

## ade/src/ui/theme.rs

- [x] `installs_the_rokartur_ui_palette_with_the_accent_as_the_selection` — [the page takes the system's appearance with @rokartur/ui's fonts and the OS accent](../ade/web/e2e/app.e2e.ts#L11).
- [x] `a_picked_dark_theme_shows_even_when_light_is_picked` — [CFG-12 a named dark theme stays dark on a light system](../ade/web/e2e/appearance.e2e.ts#L2350).

## ade/src/ui/thread.rs

- [x] `an_html_render_shows_as_a_frame_row_opened_when_drawn_and_a_thread_without_one_has_none` — [CHAT-73 CHAT-75: inline HTML follows visibility, expands and returns from a closable mini player](../ade/web/e2e/transcript.e2e.ts#L1240); [CHAT-73: visual width and color scheme survive reopening, plain messages create no frame](../ade/web/e2e/transcript.e2e.ts#L1289).
- [x] [`read_aloud_shows_a_stoppable_chip_until_the_reading_ends`](https://github.com/rokartur/agent/blob/2bfe86e47b917c055287a13a0bcb862360985db5/ade/web/e2e/thread.e2e.ts#L36)
- [x] [`expanding_a_row_keeps_its_trigger_at_the_same_y`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L423)
- [x] [`rewind_to_here_draws_the_thread_without_the_rewound_turns_and_drafts_the_prompt`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L528)
- [x] `a_recorded_subagent_shows_as_one_card_whose_timeline_holds_its_calls` — [a recorded subagent shows as one card whose steps hold its calls](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/thread.test.ts#L252).
- [x] `a_late_input_and_the_agents_own_mode_change_reach_the_call_and_the_picker` — [CHAT-43: a late tool input and mode update reach the call and picker](../ade/web/e2e/side-chat.e2e.ts#L554).
- [x] `resuming_a_tui_session_in_chat_shows_the_conversation_the_agent_replays` — [the agent's replay replaces the prompts ADE typed into a TUI](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/thread.test.ts#L295); [AGT-38/39 terminal agents share no PTY, finish in background and replay only Claude](../ade/web/e2e/agent-terminal.e2e.ts#L47).
- [x] [`a_drag_along_the_minimap_scrolls_through_the_thread`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L562)
- [x] [`an_html_render_scrolled_above_the_view_stays_in_a_closable_mini_player`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L55)
- [x] `with_reduced_motion_the_working_indicator_draws_no_frames` — [NAV-06: changing system motion during a turn stops and resumes the working indicator](../ade/web/e2e/accessibility.e2e.ts#L23).
- [x] [`a_thread_marks_where_the_events_since_the_last_visit_start`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L623)
- [x] `find_steps_to_the_matching_row_and_hidden_tool_calls_leave_the_list` — [mod+f finds in the thread, steps to each match off screen and paints the one shown](../ade/web/e2e/thread.e2e.ts#L109); [CHAT-53: find temporarily reveals a hidden reply in zen](../ade/web/e2e/thread.e2e.ts#L1294). Hidden replies show while finding; hidden tool calls now stay hidden.
- [x] `find_steps_through_each_match_inside_a_row` — [find lists each match by its row and its place in the row, in either case](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/thread.test.ts#L129).
- [x] `the_agents_skills_and_session_links_draw_as_prompt_chips` — [CHAT-29: sent skill and session chips distinguish missing sessions and ignore code](../ade/web/e2e/thread.e2e.ts#L1325).
- [x] `a_missing_folder_gets_a_banner_and_a_chosen_folder_takes_its_place` — [BAR-54 PRJ-21: a missing folder recovers in the same session through ${action}](../ade/web/e2e/workspaces.e2e.ts#L397).
- [x] `a_prompt_from_diff_comments_shows_as_a_card_of_its_comments` — [DIFF-07 DIFF-08: voice on removed lines, ranges, session-bound chips, single edit and deletion, sent card](../ade/web/e2e/review-git.e2e.ts#L437).
- [x] `the_turn_row_sits_under_the_reply_while_it_runs_and_heads_the_turn_once_it_ends` — [a finished turn folds its work under its head; a cut record says so (CHAT-51, CHAT-57)](../ade/web/e2e/transcript.e2e.ts#L365).
- [x] `the_worktree_steps_share_one_line_until_the_first_prompt` — [the worktree steps share one line until the first prompt](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/thread.test.ts#L240).
- [x] `the_setup_card_shows_each_line_of_the_script_as_it_comes_and_goes_when_it_ends` — [a running job shows its last step, the log region and a Cancel, but no Retry](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/worktrees.test.tsx#L285).

## ade/src/ui/workspace.rs

- [x] `the_default_choice_puts_the_next_session_in_a_new_worktree_from_the_current_branch` — [PRJ-08: opt-in branch naming after one turn uses a free name in ${mode} mode](../ade/web/e2e/workspaces.e2e.ts#L625).
- [x] `a_typed_commit_id_is_offered_first_and_a_worktree_starts_there` — [PRJ-09: a typed commit leads the list, a missing configured ref stays visible and Local keeps a subfolder](../ade/web/e2e/workspaces.e2e.ts#L590).
- [x] `a_configured_start_point_no_ref_has_yet_is_offered_not_replaced_by_head` — [PRJ-09: a typed commit leads the list, a missing configured ref stays visible and Local keeps a subfolder](../ade/web/e2e/workspaces.e2e.ts#L590).
- [x] `current_checkout_puts_the_session_in_the_project_folder_below_the_repo_root` — [PRJ-09: a typed commit leads the list, a missing configured ref stays visible and Local keeps a subfolder](../ade/web/e2e/workspaces.e2e.ts#L590).
- [x] `run_approves_the_script_as_written_not_as_shown` — [writes out a character that would hide or reorder what runs](https://github.com/rokartur/agent/blob/da6644a640890c773d8a14023af8ee9e86942d0b/ade/web/src/worktrees.test.tsx#L277).
- [x] `a_failed_setup_script_shows_its_error_and_the_agent_starts_all_the_same` — [PRJ-18: failed setup can warm a verified agent but a pending prompt needs explicit confirmation](../ade/web/e2e/workspaces.e2e.ts#L496). The agent still warms, but a waiting prompt now asks before it goes on.
- [x] `the_first_prompt_goes_only_after_the_approved_setup_script_exits` — [PRJ-18: the first prompt waits for successful setup](../ade/web/e2e/workspaces.e2e.ts#L548).
- [x] `a_second_session_with_the_same_id_never_runs_in_the_first_ones_worktree` — [PRJ-10: a duplicate session cannot take a checkout and closing during setup prevents delayed startup](../ade/web/e2e/workspaces.e2e.ts#L448).
- [x] `a_session_closed_during_its_setup_never_starts_its_agent` — [PRJ-10: a duplicate session cannot take a checkout and closing during setup prevents delayed startup](../ade/web/e2e/workspaces.e2e.ts#L448).
