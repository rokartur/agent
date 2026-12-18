# ADE window test migration

Track the native window tests from [the migration baseline](https://github.com/rokartur/agent/tree/d00a66b69ea114e3c026bf0049353dd513ca01b3/ade/src) against the Playwright suite for [#497](https://github.com/rokartur/agent/issues/497). Each checked row links to the scenario exercising its behavior. Unchecked rows still need a coverage review or a port. Record the reason beside any test retired at cutover.

## ade/src/keys.rs

- [ ] `every_command_has_its_own_id_and_a_default_key_that_parses`

## ade/src/main.rs

- [x] [`the_title_menu_renames_the_session_and_the_toggles_hide_the_side_panes`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L585)
- [ ] `a_session_switched_from_the_sidebar_gets_unread_when_its_turn_ends_elsewhere`
- [x] [`a_fork_from_a_reply_holds_the_events_up_to_it_and_none_after_in_its_own_worktree`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L144)
- [ ] `mod_shift_s_opens_a_side_chat_copy_in_the_right_panel_that_reports_to_none`
- [ ] `a_btw_prompt_goes_to_a_side_chat_and_not_to_the_thread`
- [ ] `a_subagent_card_opens_its_timeline_in_the_overview_tab`
- [ ] `a_child_on_another_agent_reports_its_final_reply_into_its_parents_log`
- [ ] `a_review_childs_findings_arrive_in_the_parent_thread_as_one_card`
- [ ] `a_peer_message_to_a_thread_arrives_there_as_a_prompt_not_from_the_user`
- [ ] `a_coordinator_runs_its_crew_in_dependency_order_holds_their_reports_and_a_gate_and_stops_them`
- [ ] `stopping_a_parent_stops_its_child`
- [ ] `a_notification_click_after_its_session_moved_still_focuses_that_session`
- [ ] `the_bell_lists_a_turn_finished_elsewhere_and_mark_all_read_clears_it_from_the_bell_and_the_activity_page`
- [ ] `a_waiting_request_posts_needs_you_and_a_muted_project_or_category_posts_nothing`
- [ ] `the_bell_counts_the_sessions_that_need_you_and_its_popover_opens_each`
- [ ] `the_sidebar_footer_opens_one_page_at_a_time`
- [ ] `files_dropped_on_a_session_row_open_it_with_them_attached`
- [ ] `hovering_a_session_row_shows_its_card`
- [x] [`a_server_started_in_the_worktree_shows_in_the_status_bar_and_as_a_card_in_the_browser`](https://github.com/rokartur/agent/blob/eba5474a5fcea0363835779a68d19d004c5730a8/ade/web/e2e/browser.e2e.ts#L28)
- [ ] `a_design_mode_pick_lands_in_the_draft_with_its_selector_and_computed_styles`
- [ ] `the_keep_awake_segment_shows_a_running_turn_and_a_click_lets_the_mac_sleep`
- [x] [`the_composer_of_an_empty_session_sits_in_the_middle_until_the_first_prompt`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L97)
- [ ] `no_project_opens_a_menu_of_projects_and_a_pick_starts_a_session_there`
- [ ] `polish_switches_the_sidebar_and_composer_strings`
- [ ] `triage_starts_a_session_whose_prompt_names_the_log_file`
- [ ] `a_prompt_link_opens_a_new_session_holding_the_draft_and_sends_nothing`
- [ ] `the_first_run_pane_starts_a_session_in_the_picked_folder`
- [ ] `a_downloaded_release_shows_the_update_pill`
- [ ] `the_first_run_pane_is_the_one_way_to_start`
- [ ] `an_error_banner_row_shares_the_composers_column`
- [ ] `each_new_session_gets_its_own_worktree_in_its_project_and_a_removal_archives_it_without_warming_an_agent`
- [ ] `diff_comments_stay_with_their_session_across_a_switch`
- [ ] `a_worktree_being_set_up_shows_its_step_in_its_row_and_in_the_sidebar_callout`
- [ ] `scratch_sessions_get_their_own_folders_and_one_can_become_a_project`
- [ ] `a_prompt_sent_to_two_more_models_starts_a_session_and_worktree_for_each`
- [ ] `the_empty_session_screen_of_a_worktree_session_names_its_project`
- [ ] `the_title_bar_shows_a_renamed_branch_at_once`
- [ ] `the_title_bar_drops_the_branch_once_a_refresh_finds_head_detached`
- [ ] `a_first_prompt_in_the_main_checkout_moves_the_session_into_a_new_worktree`
- [ ] `a_first_prompt_from_a_lane_moves_its_session_into_a_new_worktree`
- [ ] `a_settings_change_reaches_the_thread_and_composer_of_an_open_lane`
- [ ] `a_prompt_to_a_held_session_waits_for_the_hold_even_with_its_agent_running`
- [ ] `a_first_prompt_sent_before_the_pickers_read_the_repo_waits_for_them_and_goes_to_a_new_worktree`
- [ ] `open_diff_shows_the_panel_and_jumps_once_the_file_is_listed`
- [ ] `the_files_tab_takes_the_right_panel_and_open_diff_brings_the_diff_back`
- [ ] `a_new_session_in_a_project_not_shown_starts_in_the_worktree_its_pickers_name`
- [ ] `a_prompt_to_another_model_sent_before_the_pickers_read_the_repo_goes_to_a_new_worktree`
- [ ] `the_workspace_and_branch_pickers_open_from_their_shortcuts`
- [ ] `the_workspace_pickers_line_up_with_the_composer_in_a_wide_card`
- [ ] `a_new_session_from_the_scratch_group_gets_a_folder_of_its_own`
- [ ] `a_render_reads_no_agent_json`
- [ ] `a_notice_that_leaves_the_branch_as_it_was_runs_no_gh`
- [ ] `a_removed_worktree_takes_its_sessions_agent_with_it`
- [ ] `delete_on_a_session_in_an_ade_worktree_discards_the_worktree_then_deletes_the_session`
- [ ] `a_thread_moved_to_another_project_runs_there`
- [x] [`cmd_q_while_a_turn_runs_holds_under_an_overlay_and_a_release_lets_go`](https://github.com/rokartur/agent/blob/f9f7cab0/ade/web/e2e/window.e2e.ts#L314)
- [ ] `cmd_q_quits`
- [x] `a_command_rebound_in_keybindings_json_runs_on_the_new_key_and_not_the_old` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [x] `a_binding_written_while_running_moves_the_command_to_the_new_key_and_null_unassigns_it` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [ ] `the_tab_commands_step_through_the_panel_tabs_and_back_to_the_recent_one`
- [x] `mod_j_narrowed_to_a_status_shows_the_picked_session_on_enter` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [ ] `mod_p_finds_a_file_by_a_fuzzy_query_and_enter_opens_it`
- [ ] `mod_shift_j_finds_a_word_in_a_closed_session_and_enter_shows_it`
- [x] `mod_k_runs_the_command_typed_into_it` — [test in #617](https://github.com/rokartur/agent/blob/faec519/ade/web/e2e/keys.e2e.ts)
- [ ] `the_shortcut_sheet_lists_every_command_with_its_key`
- [ ] `f6_walks_focus_through_the_sidebar_thread_composer_and_right_panel_and_the_sidebar_opens_a_session_by_keys`
- [ ] `the_shown_sessions_turn_status_reaches_the_window_title_and_the_screen_reader`
- [ ] `hovering_the_chat_tab_title_shows_its_sessions_card`
- [ ] `a_split_layout_comes_back_in_a_window_opened_on_the_same_store`
- [ ] `a_popped_out_chat_comes_back_to_the_main_window_with_its_draft_when_its_window_closes`
- [x] [`a_layout_saved_while_the_chat_is_popped_out_has_the_chat_in_the_center_after_a_restart`](https://github.com/rokartur/agent/blob/f9f7cab0/ade/web/e2e/window.e2e.ts#L99)
- [ ] `open_in_new_lane_from_the_sidebar_shows_the_session_beside_the_chat_which_keeps_its_own_session_diff_and_title`
- [ ] `opening_a_session_the_chat_or_a_lane_already_shows_focuses_it_instead_of_a_second_lane`
- [x] [`a_lane_comes_back_after_a_restart_with_its_session`](https://github.com/rokartur/agent/blob/f9f7cab0/ade/web/e2e/window.e2e.ts#L57)
- [ ] `sent_next_and_sent_new_from_a_lanes_composer_show_the_next_session_in_that_lane`
- [ ] `a_lanes_tab_has_the_plus_menu_and_a_context_menu_that_copies_its_session_id_and_closes_the_others`
- [ ] `close_tab_closes_the_focused_lane`
- [ ] `the_terminal_drawer_follows_the_shown_sessions_worktree`
- [ ] `new_terminal_in_a_panes_plus_menu_opens_a_terminal_tab`
- [ ] `the_thread_details_show_the_sessions_folder_and_branch`

## ade/src/session.rs

- [ ] `a_session_waiting_on_checks_gets_one_prompt_with_the_failing_check_and_none_when_ignored`
- [ ] `a_background_command_that_exits_after_the_turn_wakes_the_session_with_its_last_lines`
- [ ] `after_two_sessions_push_one_branch_only_the_last_gets_its_review`
- [ ] `a_child_never_runs_looser_than_its_parent_and_is_one_generation_deep`
- [ ] `a_policy_that_caps_the_mode_at_ask_hides_full_access_and_fails_a_start_in_it`
- [ ] `a_rewind_retires_rows_that_stay_retired_after_a_reopen_while_the_log_keeps_them`
- [ ] `a_handoff_of_a_200000_token_thread_sends_at_most_16000_tokens`
- [ ] `an_at_thread_attaches_that_threads_transcript`
- [ ] `a_turn_left_open_by_a_crash_ends_as_aborted`
- [ ] `close_cancels_open_requests_and_its_handle_ends_with_the_agent`
- [ ] `an_imported_claude_session_resumes_its_agent_by_the_files_session_id`
- [ ] `two_sessions_under_two_accounts_each_start_their_agent_in_its_own_config_directory`
- [ ] `a_new_session_takes_the_account_its_agent_picks_and_its_agent_gets_the_mcp_servers`
- [ ] `a_hibernated_session_releases_its_agent_and_resumes_the_same_agent_session`
- [ ] `a_claude_code_session_that_exits_in_its_terminal_restarts_and_resumes_in_chat_with_the_same_agent_session`
- [ ] `an_agent_picked_while_the_warm_one_starts_gets_none_of_its_events`
- [ ] `the_first_turn_names_the_branch_of_the_sessions_worktree`
- [ ] `a_side_turn_turns_down_a_permission_request_and_ends_at_its_deadline`
- [ ] `a_side_turn_of_a_terminal_agent_starts_no_second_tui`
- [ ] `a_terminal_agent_shows_its_tui_working_and_a_finished_turn_while_hidden_as_unread`

## ade/src/ui/composer.rs

- [ ] `a_stashed_draft_comes_back_and_an_archived_session_is_read_only`
- [ ] `a_session_on_an_unreachable_computer_is_read_only_until_it_is_back`
- [ ] `a_secret_answer_is_masked_and_never_written_to_the_log`
- [ ] `dictation_shows_its_pill_while_recording_and_fills_the_draft`
- [ ] `clicking_the_context_meter_opens_its_details`
- [ ] `a_recorded_codex_rate_limit_shows_its_use_and_reset_by_the_context_meter`
- [ ] `icon_buttons_are_control_small_square_and_labeled_buttons_control_high`
- [ ] `a_narrow_composer_folds_its_pickers_into_one_menu`
- [ ] `the_model_picker_sits_by_the_send_button_and_holds_the_mode_and_the_agent`
- [ ] `picking_a_file_from_the_at_menu_leaves_a_chip`
- [ ] `picking_a_pull_request_from_the_at_menu_attaches_its_title_body_and_diff`
- [ ] `a_hidden_skill_is_left_out_of_the_slash_and_dollar_menus`
- [ ] `a_prompt_sent_during_a_turn_queues_and_goes_when_the_turn_ends_unless_stopped`
- [ ] `picking_an_agent_before_the_first_prompt_replaces_the_warm_one`

## ade/src/ui/diff.rs

- [ ] `a_folder_outside_any_repository_shows_no_error`
- [ ] `the_pane_lists_the_worktrees_changes_and_marks_the_agents_lines`
- [ ] `nothing_is_merged_discarded_or_sent_while_the_agents_turn_runs`
- [ ] `a_dirty_merge_is_refused_before_the_cleanup_script_is_asked_about`
- [ ] `a_discard_asks_first_when_it_would_delete_ignored_files`
- [ ] `escape_on_the_cleanup_question_cancels_the_discard`
- [ ] `a_failed_approval_shows_in_the_pane`
- [ ] `refreshes_asked_for_during_a_read_run_once_after_it_and_an_action_stays_guarded`
- [ ] `comments_live_on_the_session_and_keep_the_side_they_were_made_on`
- [ ] `a_session_moved_to_another_folder_shows_its_changes`
- [ ] `a_worktree_another_sessions_turn_runs_in_is_not_discarded_but_a_stale_index_flag_does_not_block`
- [ ] `write_fills_the_commit_message_from_a_side_turn`
- [ ] `create_pr_sends_the_title_and_body_the_side_turn_wrote_to_gh`
- [ ] `the_tree_lists_each_changed_file_under_its_folder_with_status_and_line_counts`
- [ ] `a_merge_conflict_marks_the_conflicted_files_in_the_tree`
- [ ] `a_picked_base_leaves_out_what_it_already_has_and_a_detached_head_shows_a_badge`
- [ ] `find_in_the_diff_counts_matches_in_either_case_and_steps_through_them`
- [ ] `a_narrow_pane_keeps_the_summary_beside_send_comments_and_the_find_counter_at_its_width`
- [ ] `a_file_ticked_in_the_pane_is_staged`
- [ ] `commit_all_empties_the_message_once_the_commit_is_made`

## ade/src/ui/editor.rs

- [x] `the_status_line_names_the_cursor_line_s_author` — [test in #615](https://github.com/rokartur/agent/blob/6bc869f/ade/web/e2e/window.e2e.ts)
- [x] `an_edit_is_saved_after_a_pause` — [The files tab opens a file…](../ade/web/e2e/window.e2e.ts)
- [x] `a_file_changed_on_disk_under_unsaved_edits_loses_neither_side` — [The files tab opens a file…](../ade/web/e2e/window.e2e.ts)
- [x] `a_clean_editor_takes_the_disk_s_change` — [The files tab opens a file…](../ade/web/e2e/window.e2e.ts)
- [ ] `a_markdown_file_opens_as_a_preview_and_its_comment_joins_the_diff_s`

## ade/src/ui/files.rs

- [ ] `a_files_view_lists_nothing_until_its_tab_asks`
- [ ] `a_file_written_on_disk_shows_in_the_tree_with_its_git_status`
- [x] `removing_the_watched_folder_closes_the_watcher_cleanly` — [test in #615](https://github.com/rokartur/agent/blob/6bc869f/ade/core/src/file_watch.rs)

## ade/src/ui/forge.rs

- [x] [`with_a_fake_gh_the_pull_request_page_lists_the_checks_and_the_merge_menu_names_the_blocking_reason`](https://github.com/rokartur/agent/blob/6967cd80fbf54c6654d4bf73cd64f6bae661914c/ade/web/e2e/forge.e2e.ts#L66)
- [x] [`a_fake_side_turn_with_three_stops_steps_the_diff_to_each_file_and_line`](https://github.com/rokartur/agent/blob/6967cd80fbf54c6654d4bf73cd64f6bae661914c/ade/web/e2e/forge.e2e.ts#L93)
- [x] [`linking_an_issue_to_a_session_stores_the_link_in_the_index`](https://github.com/rokartur/agent/blob/6967cd80fbf54c6654d4bf73cd64f6bae661914c/ade/web/e2e/forge.e2e.ts#L119)

## ade/src/ui/mod.rs

- [ ] `the_items_keep_their_sizes_names_and_roles`

## ade/src/ui/model_picker.rs

- [ ] `picking_another_agents_model_before_the_first_prompt_runs_that_agent_on_that_model`
- [ ] `the_bottom_row_sets_the_agents_speed_and_its_switch`
- [ ] `the_star_the_row_menu_and_cmd_d_change_the_favorites_the_star_column_lists`
- [ ] `after_the_first_prompt_the_menu_hands_the_thread_to_another_agent`
- [ ] `the_trigger_reads_model_and_effort_and_cmd_digit_picks_a_model`

## ade/src/ui/projects.rs

- [ ] `an_added_project_is_listed_without_a_session_and_its_override_wins_over_agent_json`
- [ ] `leaving_a_field_unchanged_writes_no_project_record`
- [ ] `an_unset_field_shows_the_value_it_inherits_and_where_from`

## ade/src/ui/settings.rs

- [ ] `a_key_set_at_project_scope_is_marked_as_overriding_settings_json`
- [ ] `the_pages_come_from_the_settings_schema_with_enum_choices`
- [ ] `the_recorder_binds_the_next_key_press_and_escape_cancels`

## ade/src/ui/sidebar.rs

- [ ] `agent_status_from_a_sessions_worktree_shows_on_its_row`
- [ ] `a_child_is_listed_under_its_parent_and_folds_away`
- [ ] `a_coordinator_lists_only_the_crew_that_needs_you_until_its_crew_is_shown`
- [ ] `a_drop_reorders_drafts_come_first_and_a_hidden_project_leaves_the_list`
- [ ] `a_hover_card_shows_the_pull_request_the_configured_gh_reports`
- [ ] `an_untitled_session_is_named_in_the_callout_as_in_its_row`
- [ ] `a_session_whose_folder_was_gone_at_start_shows_in_the_callout_unopened`
- [x] `three_picked_sessions_archive_with_one_action_and_one_undo_restores_all_three` — [three picked sessions archive…](../ade/web/e2e/sidebar.e2e.ts)
- [ ] `the_chips_filter_the_list_by_status_agent_and_project`

## ade/src/ui/surface.rs

- [ ] `hide_saves_the_draft_and_the_next_surface_of_the_session_shows_it`

## ade/src/ui/term.rs

- [ ] `output_redraws_the_tab_strip_only_when_a_title_changes`
- [ ] `a_folders_first_terminals_are_the_default_tabs_of_agent_json`
- [ ] `a_terminal_of_another_worktree_does_not_wake_the_terminals`
- [ ] `a_tab_dropped_on_a_panes_edge_splits_it_and_both_tabs_keep_their_state`
- [ ] `hovering_a_terminal_tab_shows_its_working_directory`
- [x] `closing_a_tab_with_a_running_terminal_asks_first` — [An ended shell says how…](../ade/web/e2e/window.e2e.ts)
- [ ] `a_terminal_tabs_context_menu_copies_its_id_splits_it_and_closes_the_others`
- [ ] `text_from_an_input_method_and_a_dead_key_reaches_the_program_as_utf8`

## ade/src/ui/theme.rs

- [ ] `installs_the_rokartur_ui_palette_with_the_accent_as_the_selection`
- [ ] `a_picked_dark_theme_shows_even_when_light_is_picked`

## ade/src/ui/thread.rs

- [ ] `an_html_render_shows_as_a_frame_row_opened_when_drawn_and_a_thread_without_one_has_none`
- [x] [`read_aloud_shows_a_stoppable_chip_until_the_reading_ends`](https://github.com/rokartur/agent/blob/2bfe86e47b917c055287a13a0bcb862360985db5/ade/web/e2e/thread.e2e.ts#L36)
- [x] [`expanding_a_row_keeps_its_trigger_at_the_same_y`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L423)
- [x] [`rewind_to_here_draws_the_thread_without_the_rewound_turns_and_drafts_the_prompt`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L528)
- [ ] `a_recorded_subagent_shows_as_one_card_whose_timeline_holds_its_calls`
- [ ] `a_late_input_and_the_agents_own_mode_change_reach_the_call_and_the_picker`
- [ ] `resuming_a_tui_session_in_chat_shows_the_conversation_the_agent_replays`
- [x] [`a_drag_along_the_minimap_scrolls_through_the_thread`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L562)
- [x] [`an_html_render_scrolled_above_the_view_stays_in_a_closable_mini_player`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L55)
- [ ] `with_reduced_motion_the_working_indicator_draws_no_frames`
- [x] [`a_thread_marks_where_the_events_since_the_last_visit_start`](https://github.com/rokartur/agent/blob/4633005536736407bee2c2321004c50a8816f194/ade/web/e2e/thread.e2e.ts#L623)
- [ ] `find_steps_to_the_matching_row_and_hidden_tool_calls_leave_the_list`
- [ ] `find_steps_through_each_match_inside_a_row`
- [ ] `the_agents_skills_and_session_links_draw_as_prompt_chips`
- [ ] `a_missing_folder_gets_a_banner_and_a_chosen_folder_takes_its_place`
- [ ] `a_prompt_from_diff_comments_shows_as_a_card_of_its_comments`
- [ ] `the_turn_row_sits_under_the_reply_while_it_runs_and_heads_the_turn_once_it_ends`
- [ ] `the_worktree_steps_share_one_line_until_the_first_prompt`
- [ ] `the_setup_card_shows_each_line_of_the_script_as_it_comes_and_goes_when_it_ends`

## ade/src/ui/workspace.rs

- [ ] `the_default_choice_puts_the_next_session_in_a_new_worktree_from_the_current_branch`
- [ ] `a_typed_commit_id_is_offered_first_and_a_worktree_starts_there`
- [ ] `a_configured_start_point_no_ref_has_yet_is_offered_not_replaced_by_head`
- [ ] `current_checkout_puts_the_session_in_the_project_folder_below_the_repo_root`
- [ ] `run_approves_the_script_as_written_not_as_shown`
- [ ] `a_failed_setup_script_shows_its_error_and_the_agent_starts_all_the_same`
- [ ] `the_first_prompt_goes_only_after_the_approved_setup_script_exits`
- [ ] `a_second_session_with_the_same_id_never_runs_in_the_first_ones_worktree`
- [ ] `a_session_closed_during_its_setup_never_starts_its_agent`
