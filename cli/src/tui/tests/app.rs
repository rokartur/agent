use super::*;

#[test]
fn a_page_published_with_no_terminal_attached_opens_in_the_next_one_that_attaches() {
    let home = std::env::temp_dir().join(format!("agent-tui-page-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let (client, _) = crate::api::images::tests::fake_codex_client(&home, &[]);
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let agent = Agent::new(client, &settings, home.clone(), cwd, session, home.join("sessions"), None);
    let setup = Setup {
        home: home.clone(),
        settings,
        trust_for_run: None,
        thinking_flag: false,
        prompt: None,
        pick_session: false,
        startup_errors: Vec::new(),
        plugin_updates: Vec::new(),
        missing_cwd: None,
        placed: None,
        journal: String::new(),
    };
    let mut app = App::new(&agent, setup, mpsc::channel().0, mpsc::channel().0);

    app.agent_event(Event::OpenPage("http://127.0.0.1:1/t/1".into()));
    let (first, first_lines) = server::Client::fake(1);
    app.add_client(first);
    let (second, second_lines) = server::Client::fake(2);
    app.add_client(second);
    app.agent_event(Event::OpenPage("http://127.0.0.1:1/t/2".into()));
    std::fs::remove_dir_all(&home).ok();

    let opened = |lines: &mpsc::Receiver<String>| lines.try_iter().filter(|line| line.contains("\"open\"")).collect::<Vec<_>>();
    assert_eq!(opened(&first_lines), [json!({"open": "http://127.0.0.1:1/t/1"}).to_string()]);
    assert_eq!(opened(&second_lines), [json!({"open": "http://127.0.0.1:1/t/2"}).to_string()], "no terminal typed yet, so the last one attached opens it");
}

#[test]
fn export_and_import_expand_a_leading_tilde_to_home() {
    let home = std::env::temp_dir().join(format!("agent-tui-tilde-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (commands, sent) = mpsc::channel();
    app.commands = commands;

    app.submit("/export ~/out.jsonl".into(), false);
    app.submit("/import ~/in.jsonl".into(), false);
    app.submit("/export ../sub/out.jsonl".into(), false);

    let user_home = PathBuf::from(std::env::var("HOME").unwrap());
    let Ok(Command::Export(out)) = sent.try_recv() else { panic!("/export sent no Export") };
    let Ok(Command::Import(file)) = sent.try_recv() else { panic!("/import sent no Import") };
    assert_eq!((out, file), (user_home.join("out.jsonl"), user_home.join("in.jsonl")));
    let Ok(Command::Export(relative)) = sent.try_recv() else { panic!("/export sent no Export") };
    assert_eq!(relative, app.cwd.join("../sub/out.jsonl"));
}

#[test]
fn only_commands_that_change_the_conversation_wait_for_the_turn() {
    let home = std::env::temp_dir().join(format!("agent-tui-mid-turn-commands-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (commands, sent) = mpsc::channel();
    app.commands = commands;
    app.working = Some(Instant::now());

    for command in ["/context", "/changes", "/rename-title-ai"] {
        app.submit(command.into(), false);
    }
    assert!(matches!(sent.try_iter().collect::<Vec<_>>()[..], [Command::Context, Command::Changes, Command::RenameTitle]));
    app.submit("/plan".into(), false);
    assert_eq!(*app.plan.lock().unwrap(), Plan::Drafting);
    app.submit("/plan exit".into(), false);
    assert_eq!(*app.plan.lock().unwrap(), Plan::Off);
    app.submit("/mcp".into(), false);
    assert!(matches!(app.panel.take(), Some(Panel::Mcp { .. })));
    assert!(app.queued_commands.is_empty());
    while sent.try_recv().is_ok() {}

    for command in ["/plan a refactor", "/clear", "/new", "/compact", "/clone", "/branch", "/rewind", "/cd /"] {
        app.submit(command.into(), false);
    }
    *app.plan.lock().unwrap() = Plan::Ready("Do it.".into());
    app.submit("/plan".into(), false);
    assert_eq!(app.queued_commands.len(), 9);
    assert!(app.panel.is_none() && sent.try_recv().is_err(), "none of them reaches the agent before the turn ends");
}

#[test]
fn a_suggested_title_names_only_the_session_it_was_asked_for() {
    let home = std::env::temp_dir().join(format!("agent-tui-suggested-title-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (commands, sent) = mpsc::channel();
    app.commands = commands;
    app.handle(Msg::TitleSuggested { session: "another".into(), title: Ok("Wrong".into()) });
    assert!(sent.try_recv().is_err());
    app.handle(Msg::TitleSuggested { session: app.session_id.clone(), title: Ok("Right".into()) });
    assert!(matches!(sent.try_recv(), Ok(Command::Rename(title)) if title == "Right"));
}

#[test]
fn claude_and_codex_command_names_reach_the_same_commands() {
    let home = std::env::temp_dir().join(format!("agent-tui-aliases-{}", std::process::id()));
    let mut app = test_app(&home);
    let (commands, sent) = mpsc::channel();
    app.commands = commands;
    let other = home.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let last = |app: &App| match &app.entries.last().unwrap().item {
        Item::System { text, .. } => text.clone(),
        Item::Error(text) => format!("error: {text}"),
        _ => String::new(),
    };

    app.submit(format!("/cd {}", other.display()), false);
    let Ok(Command::Worktree(moved)) = sent.try_recv() else { panic!("/cd sent no move") };
    assert_eq!(moved, crate::process::canonicalize(&other).unwrap());
    app.working = None;
    app.submit("/cd missing-dir".into(), false);
    assert!(last(&app).starts_with("error: Cannot open missing-dir"));
    app.submit("/new".into(), false);
    assert!(sent.try_iter().any(|command| matches!(command, Command::Clear)));
    app.working = None;
    app.submit("/branch".into(), false);
    assert!(matches!(sent.try_recv(), Ok(Command::Clone)));
    app.working = None;
    app.submit("/rename Budget".into(), false);
    assert!(matches!(sent.try_recv(), Ok(Command::Rename(title)) if title == "Budget"));
    app.submit("/rename".into(), false);
    assert_eq!(last(&app), "error: Usage: /rename-title <name>");
    app.submit("/rewind".into(), false);
    assert!(matches!(sent.try_recv(), Ok(Command::RewindPoints)));
    app.submit("/release-notes".into(), false);
    assert!(last(&app).contains(&format!("/releases/tag/v{}", env!("CARGO_PKG_VERSION"))), "{}", last(&app));
    app.submit("/add-dir ../x".into(), false);
    assert!(matches!(sent.try_recv(), Ok(Command::Workspace(args)) if args == "add ../x"));
    app.submit("/pwd".into(), false);
    assert_eq!(last(&app), app.cwd.display().to_string());
    app.submit("/approvals accept edits".into(), false);
    assert_eq!(app.settings.permission_mode, Mode::AcceptEdits);
    app.submit("/status".into(), false);
    let status = app.frame(100, 40).0.iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(status.contains("Speed:") && status.contains("Context:") && status.contains("Update channel:"), "{status}");
    for (command, tab) in [("/status", 0), ("/stats", 3), ("/cost", 2)] {
        app.submit(command.into(), false);
        assert!(matches!(&app.panel, Some(Panel::SettingsInfo(info)) if info.tab == tab), "{command}");
    }
    app.panel = None;
    app.submit("/diff".into(), false);
    assert!(app.git_sidebar.open);
    app.submit("/ps".into(), false);
    assert!(last(&app).starts_with("No background tasks yet"));
    for answer in ["first", "second"] {
        app.push(Item::Assistant { text: answer.into(), thinking: String::new() });
    }
    app.submit("/copy 2".into(), false);
    assert!(matches!(&app.pending_copy, Some(Copied::Line(text)) if text.contains("2 from the end")));
    assert_eq!(app.answers().nth(1).as_deref(), Some("first"));
    app.submit("/copy 3".into(), false);
    assert_eq!(last(&app), "error: There are fewer than 3 agent messages.");
    let help = app.slash_commands.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>();
    std::fs::remove_dir_all(&home).ok();
    for alias in ["new", "rename", "branch", "approvals", "cost", "stats", "status", "diff", "cd", "pwd", "add-dir", "ps", "release-notes"] {
        assert!(help.contains(&alias), "{alias} is missing from /help and completion");
    }
}

#[test]
fn an_unknown_command_shows_an_error_and_a_path_still_reaches_the_model() {
    let home = std::env::temp_dir().join(format!("agent-tui-unknown-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (commands, sent) = mpsc::channel();
    app.commands = commands;

    for unknown in ["/dupa", "/skill:missing do it"] {
        app.submit(unknown.into(), false);
        assert!(sent.try_recv().is_err(), "{unknown} reached the agent");
        assert!(matches!(&app.entries.last().unwrap().item, Item::Error(error) if error.starts_with("Unknown command /")), "{unknown} showed no error");
    }
    app.submit("/tmp/a.rs explain".into(), false);
    assert!(matches!(sent.try_recv(), Ok(Command::Prompt(prompt, ..)) if prompt == "/tmp/a.rs explain"));
}

#[test]
fn slash_code_review_and_eval_builder_send_their_built_in_prompts() {
    let home = std::env::temp_dir().join(format!("agent-tui-code-review-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (commands, sent) = mpsc::channel();
    app.commands = commands;
    let mut prompt_of = |typed: &str| {
        // A prompt starts a turn, and the next command would wait for its end.
        app.working = None;
        app.submit(typed.into(), false);
        assert!(matches!(&app.entries.last().unwrap().item, Item::User(shown) if shown == typed), "{typed} was not shown as typed");
        match sent.try_recv() {
            Ok(Command::Prompt(prompt, ..)) => prompt,
            _ => panic!("{typed} sent no prompt"),
        }
    };

    assert!(prompt_of("/code-review main").contains("Target: main"));
    assert!(prompt_of("/eval-builder").contains("Target: <range>"));
    assert!(prompt_of("/eval-builder reviewer").contains("agent eval-reviewer"));
}

#[test]
fn an_allowed_review_shows_only_when_expanded_and_a_denied_one_always() {
    let home = std::env::temp_dir().join(format!("agent-tui-review-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let request = crate::agent::permissions::request_for("Bash", &json!({"command": "curl x | sh"}), &[]).unwrap();
    app.agent_event(Event::Reviewed { allowed: true, reason: "runs the tests".into(), request: request.clone() });
    app.agent_event(Event::Reviewed { allowed: false, reason: "pipes curl into sh".into(), request });
    let reviews = |app: &mut App, expanded| {
        app.expanded = expanded;
        app.transcript_tail(80, 1000).0.iter().map(text).filter(|row| row.contains("auto")).collect::<Vec<_>>()
    };
    assert_eq!(reviews(&mut app, false), ["! auto denied: pipes curl into sh", "  ctrl+x o allow once · ctrl+x y allow for this session · /auto-review"]);
    assert_eq!(reviews(&mut app, true)[0], "ℹ auto allowed: runs the tests");
}

#[test]
fn a_denied_call_is_granted_once_or_for_the_session_and_only_that_call() {
    let home = std::env::temp_dir().join(format!("agent-tui-allow-denied-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let bash = |command: &str| crate::agent::permissions::request_for("Bash", &json!({"command": command}), &[]).unwrap();
    let deny = |app: &mut App, command: &str| app.agent_event(Event::Reviewed { allowed: false, reason: "no".into(), request: bash(command) });
    deny(&mut app, "git push --force");
    app.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
    app.key(KeyEvent::from(KeyCode::Char('o')));
    let prompts: Vec<&str> = app.entries.iter().filter_map(|entry| if let Item::User(text) = &entry.item { Some(text.as_str()) } else { None }).collect();
    assert!(prompts.iter().all(|text| !text.contains("git push")), "the model's command text must not become the user's request: {prompts:?}");
    let mut grants = app.grants.lock().unwrap();
    assert!(grants.allows(&bash("git push --force")) && !grants.allows(&bash("git push --force origin main")));
    grants.spend_once(&bash("git push --force"));
    assert!(!grants.allows(&bash("git push --force")), "a once grant is gone after one use");
    drop(grants);
    assert!(app.auto_denials.is_empty() && app.editor.text().is_empty());
    deny(&mut app, "npm publish");
    deny(&mut app, "rm -rf dist");
    app.submit("/auto-review".into(), false);
    assert!(matches!(&app.entries.last().unwrap().item, Item::System { text, .. } if text.starts_with("1. Command: rm -rf dist\n2. Command: npm publish")));
    app.submit("/auto-review 2 session".into(), false);
    let mut grants = app.grants.lock().unwrap();
    grants.spend_once(&bash("npm publish"));
    assert!(grants.allows(&bash("npm publish")) && !grants.allows(&bash("rm -rf dist")));
    drop(grants);
    assert_eq!(app.auto_denials, [bash("rm -rf dist")]);
    app.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
    app.key(KeyEvent::from(KeyCode::Char('y')));
    let mut grants = app.grants.lock().unwrap();
    grants.spend_once(&bash("rm -rf dist"));
    assert!(grants.allows(&bash("rm -rf dist")), "Ctrl+X Y allows the newest denial for the session");
}

#[test]
fn edit_hooks_show_a_count_and_their_commands_and_failures_only_when_expanded() {
    let home = std::env::temp_dir().join(format!("agent-tui-edit-hooks-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.agent_event(Event::EditHook { label: "fmt --no-error-on-unmatched-pattern a.md".into(), failure: None });
    app.agent_event(Event::EditHook { label: "tsc".into(), failure: Some("error TS2322".into()) });
    let rows = |app: &mut App, expanded| {
        app.expanded = expanded;
        app.transcript_tail(80, 1000).0.iter().map(text).skip_while(|row| !row.contains("edit-hooks:")).collect::<Vec<_>>()
    };
    assert_eq!(rows(&mut app, false), ["✗ edit-hooks: 2 ran, 1 failed (ctrl+o to expand)"]);
    assert_eq!(rows(&mut app, true), ["✗ edit-hooks: 2 ran, 1 failed", "  ✓ fmt --no-error-on-unmatched-pattern a.md", "  ✗ tsc", "    error TS2322"]);
}

#[test]
fn ctrl_o_shows_all_thinking_only_when_the_setting_allows() {
    let home = std::env::temp_dir().join(format!("agent-tui-thinking-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.agent_event(Event::Thinking("pondering\nweighing\ndeciding".into()));
    app.agent_event(Event::Text("answer".into()));
    app.expanded = true;
    let shows = |app: &mut App, word: &str| app.transcript_tail(80, 1000).0.iter().map(text).any(|row| row.contains(word));
    assert!(shows(&mut app, "deciding"));
    app.settings.expand_thinking = false;
    assert!(shows(&mut app, "pondering") && !shows(&mut app, "deciding"));
}

#[test]
fn memory_command_persists_the_setting() {
    let home = std::env::temp_dir().join(format!("agent-tui-memory-mode-{}", std::process::id()));
    let mut app = test_app(&home);
    assert!(app.settings.memory_mode);
    app.submit("/memory".into(), false);
    assert!(matches!(app.panel, Some(Panel::Memory(_))));
    app.key(KeyCode::Enter.into());
    assert!(!crate::settings::load(&home).unwrap().memory_mode);
    app.key(KeyCode::Esc.into());
    assert!(app.panel.is_none());
    for (command, enabled) in [("/memory on", true), ("/memory off", false)] {
        app.submit(command.into(), false);
        assert_eq!(app.settings.memory_mode, enabled);
        assert_eq!(crate::settings::load(&home).unwrap().memory_mode, enabled);
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn fast_and_config_arguments_set_the_value_they_name() {
    let home = std::env::temp_dir().join(format!("agent-tui-config-args-{}", std::process::id()));
    let mut app = test_app(&home);
    let saved = |home: &Path| crate::settings::load(home).unwrap();
    for (command, speed) in [("/fast off", "standard"), ("/fast off", "standard"), ("/fast on", "fast"), ("/fast on", "fast"), ("/fast ultrafast", "ultrafast")] {
        app.submit(command.into(), false);
        assert_eq!((command, saved(&home).speed.as_str()), (command, speed));
    }
    for _ in 0..2 {
        app.submit("/config theme=light".into(), false);
        assert_eq!(saved(&home).theme, "light");
    }
    app.submit("/config auto_compact=false".into(), false);
    assert!(!saved(&home).auto_compact);
    let before = saved(&home);
    for command in ["/config theme=plaid", "/config colour=light", "/fast maybe"] {
        app.submit(command.into(), false);
        assert!(matches!(&app.entries.last().unwrap().item, Item::Error(_)), "{command}");
    }
    assert_eq!(saved(&home), before);
    app.submit("/config Speed".into(), false);
    assert!(matches!(app.panel, Some(Panel::Settings { row: Setting::Speed, query: None, focus: SettingsFocus::List })));
    app.panel = None;
    app.submit("/config".into(), false);
    assert!(matches!(app.panel, Some(Panel::Settings { query: None, .. })));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_command_run_from_the_slash_menu_goes_to_history() {
    let home = std::env::temp_dir().join(format!("agent-tui-command-history-{}", std::process::id()));
    let mut app = test_app(&home);
    app.session_path = Session::start(&app.sessions_dir, true, &app.cwd, "m").unwrap().display_path();
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    app.editor.set("/code-mo");
    app.key(KeyCode::Enter.into());
    let saved: Vec<_> = history::load(&home.join(".agents")).into_iter().map(|entry| entry.prompt).collect();
    app.key(KeyCode::Up.into());
    std::fs::remove_dir_all(&home).ok();
    assert!(app.settings.code_mode);
    assert_eq!(saved, ["/code-mode"]);
    assert_eq!(app.editor.text(), "/code-mode");
}

#[test]
fn enter_on_goal_shows_a_finished_goal_and_pause_leaves_it_finished() {
    let home = std::env::temp_dir().join(format!("agent-tui-goal-{}", std::process::id()));
    let mut app = test_app(&home);
    let mut goal = Goal::new("Deploy", None);
    goal.mark_impossible_by_model(Some("No server.")).unwrap();
    *app.goal.lock().unwrap() = Some(goal.clone());
    app.editor.set("/goal");
    app.key(KeyCode::Enter.into());
    assert!(matches!(&app.entries.last().unwrap().item, Item::System { text, .. } if *text == goal.summary()));
    app.submit("/goal pause".into(), false);
    assert!(matches!(&app.entries.last().unwrap().item, Item::Error(text) if text == "The goal is already impossible."));
    assert_eq!(app.goal.lock().unwrap().as_ref(), Some(&goal));
    // Completing the name still leaves room for an objective.
    for (typed, key) in [("/go", KeyCode::Enter), ("/goal", KeyCode::Tab)] {
        app.editor.set(typed);
        app.key(key.into());
        assert_eq!(app.editor.text(), "/goal ");
    }
    app.submit("/goal resume".into(), false);
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(app.goal.lock().unwrap().as_ref(), Some(&Goal::new("Deploy", None)));
}

#[test]
fn code_mode_and_the_parent_show_in_the_top_right_corner() {
    let home = std::env::temp_dir().join(format!("agent-tui-code-mode-{}", std::process::id()));
    let mut app = test_app(&home);
    let screen = |app: &mut App| app.frame(120, 24).0.iter().map(text).collect::<Vec<_>>();
    assert_eq!(text(&app.modes()), "permission: ask");

    app.submit("/code-mode".into(), false);
    assert!(app.settings.code_mode);
    app.started_by = Some("122d9a8d".into());
    app.settings.skill_profiles.insert("rust".into(), vec![]);
    app.settings.active_profiles = vec!["rust".into()];
    let rows = screen(&mut app);
    let corner = rows[..12].join("\n");
    assert!(corner.contains("╭") && corner.contains("╰"), "{corner}");
    assert!(corner.contains("permission: ask") && corner.contains("code mode") && corner.contains("skill profile: rust") && corner.contains("parent 122d9a8d"), "{corner}");
    assert!(corner.contains("ctx 0%"), "{corner}");

    app.started_by = None;
    app.settings.active_profiles.clear();
    app.git.branch = Some("fix".into());
    app.git.main = Some(crate::worktree::Worktree { path: app.cwd.clone(), branch: "main".into() });
    app.git.changed = 3;
    app.git.ahead = 1;
    let rows = screen(&mut app);
    let corner = rows[..12].join("\n");
    assert!(corner.contains("fix → main") && corner.contains("3 changed ↑1"), "{corner}");

    app.submit("/code-mode".into(), false);
    std::fs::remove_dir_all(&home).ok();
    assert!(!app.settings.code_mode);
    assert_eq!(text(&app.modes()), "permission: ask");
}

#[test]
fn shift_tab_cycles_permission_modes_through_plan_for_this_session_only() {
    let home = std::env::temp_dir().join(format!("agent-tui-mode-cycle-{}", std::process::id()));
    let mut app = test_app(&home);
    let before = crate::settings::load(&home).unwrap().permission_mode;
    app.apply_settings(|s| s.permission_mode = Mode::Ask);
    let mut seen = Vec::new();
    for _ in 0..4 {
        app.key(KeyCode::BackTab.into());
        let plan = matches!(*app.plan.lock().unwrap(), Plan::Drafting);
        seen.push((*app.permission_mode.lock().unwrap(), plan, text(&app.modes())));
    }
    let saved = crate::settings::load(&home).unwrap().permission_mode;
    let thinking = app.settings.thinking.clone();
    app.key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::ALT));
    let alt_t_changed_thinking = app.settings.thinking != thinking;
    app.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::ALT));
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(
        seen,
        [
            (Mode::AcceptEdits, false, "⏵⏵ accept edits".into()),
            (Mode::AcceptEdits, true, "⏸ plan · ⏵⏵ accept edits".into()),
            (Mode::Auto, false, "⏵⏵ auto".into()),
            (Mode::Ask, false, "permission: ask".into()),
        ]
    );
    assert_eq!(saved, before, "Shift+Tab does not save the mode");
    assert!(alt_t_changed_thinking);
    assert!(matches!(app.panel, Some(Panel::Models { .. })));
}
#[test]
fn the_mouse_over_a_full_screen_view_leaves_the_hidden_transcript_alone() {
    let home = std::env::temp_dir().join(format!("agent-tui-hidden-mouse-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let mut app = test_app(&home);
    let wheel = MouseEvent { kind: MouseEventKind::ScrollUp, row: 0, column: 0, modifiers: KeyModifiers::NONE };
    app.panel = Some(Panel::Diff { files: Vec::new(), index: 0, scroll: 0, lines: Vec::new() });
    app.mouse(wheel);
    app.panel = Some(Panel::Terminal { index: 0, scroll: 0, loaded: None, lines: Vec::new() });
    app.mouse(wheel);
    assert_eq!(app.scroll, 0);
    app.panel = None;
    app.mouse(wheel);
    assert_eq!(app.scroll, app.settings.scroll_lines);
}

#[test]
fn a_key_typed_before_the_trust_question_appeared_does_not_answer_it() {
    let home = std::env::temp_dir().join(format!("agent-tui-trust-{}", std::process::id()));
    std::fs::create_dir_all(home.join("project/.agents")).unwrap();
    std::fs::write(home.join("project/.agents/SYSTEM.md"), "x").unwrap();
    let mut app = test_app(&home);
    app.offer_trust();
    assert!(matches!(app.panel, Some(Panel::Trust { .. })));
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let trusted_at_once = app.settings.trusts(&app.cwd);
    let Some(Panel::Trust { opened, .. }) = &mut app.panel else { panic!("the early key closed the question") };
    *opened = Instant::now() - Duration::from_secs(1);
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let trusted = app.settings.trusts(&app.cwd);
    std::fs::remove_dir_all(&home).ok();
    assert_eq!((trusted_at_once, trusted), (false, true));
}

#[test]
fn external_imports_are_asked_about_after_trust_and_the_answer_is_saved() {
    for (key, allowed) in [(KeyCode::Char('y'), true), (KeyCode::Esc, false)] {
        let home = std::env::temp_dir().join(format!("agent-tui-imports-{allowed}-{}", std::process::id()));
        std::fs::create_dir_all(home.join("project/.agents")).unwrap();
        std::fs::write(home.join("project/.agents/SYSTEM.md"), "x").unwrap();
        std::fs::write(home.join("CLAUDE.md"), "@rules.md").unwrap();
        std::fs::write(home.join("rules.md"), "rules").unwrap();
        let mut app = test_app(&home);
        app.offer_trust();
        app.offer_external_imports();
        let Some(Panel::Trust { opened, .. }) = &mut app.panel else { panic!("trust is asked first") };
        *opened = Instant::now() - Duration::from_secs(1);
        app.key(KeyCode::Esc.into());
        let screen = app.frame(120, 25).0.iter().map(text).collect::<Vec<_>>().join("\n");
        assert!(screen.contains("rules.md"), "{screen}");
        app.key(key.into());
        let Some(Panel::ExternalImports { opened, .. }) = &mut app.panel else { panic!("the early key closed the question") };
        *opened = Instant::now() - Duration::from_secs(1);
        app.key(key.into());
        let saved = crate::settings::load(&home).unwrap();
        let answer = (saved.external_imports.len(), saved.imports_external(&app.cwd));
        app.offer_external_imports();
        std::fs::remove_dir_all(&home).ok();
        assert!(app.panel.is_none(), "it asks once");
        assert_eq!(answer, (1, allowed));
    }
}

#[test]
fn a_permission_digit_inside_the_settle_time_is_ignored_and_esc_denies() {
    let home = std::env::temp_dir().join(format!("agent-tui-permission-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (reply, decision) = mpsc::channel();
    let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "", detail: "ls".into(), grant: "bash:ls".into() };
    app.panel = Some(Panel::Permission { request, reply, index: 0, opened: Instant::now(), note: None });
    app.key(KeyEvent::from(KeyCode::Char('1')));
    app.key(KeyEvent::from(KeyCode::Down));
    let Some(Panel::Permission { index, .. }) = &app.panel else { panic!("a digit inside the settle time answered the prompt") };
    assert_eq!(*index, 1);
    app.key(KeyEvent::from(KeyCode::Esc));
    assert!(app.panel.is_none());
    assert!(matches!(decision.try_recv(), Ok(Decision::Deny)));
}

#[test]
fn a_permission_answer_carries_a_note_and_option_four_says_what_to_do_instead() {
    let home = std::env::temp_dir().join(format!("agent-tui-permission-note-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let ask = |app: &mut App, keys: &[KeyEvent], paste: &str| {
        let (reply, decision) = mpsc::channel();
        let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "", detail: "ls".into(), grant: "bash:ls".into() };
        app.panel = Some(Panel::Permission { request, reply, index: 0, opened: Instant::now() - Duration::from_secs(1), note: None });
        for (i, key) in keys.iter().enumerate() {
            if i == keys.len() - 1 && !paste.is_empty() {
                app.paste(paste);
            }
            app.key(*key);
        }
        decision.try_recv()
    };
    let enter = KeyEvent::from(KeyCode::Enter);
    let pick = |app: &mut App, key| ask(app, &[KeyEvent::from(key)], "").unwrap();
    for (digit, letter) in [('1', 'y'), ('2', 'a'), ('3', 'n')] {
        let answers = [digit, letter].map(|key| match pick(&mut app, KeyCode::Char(key)) {
            Decision::Allow => 'y',
            Decision::AllowAlways => 'a',
            Decision::Deny => 'n',
            Decision::Redirect(_) => 'r',
        });
        assert_eq!(answers, [letter; 2]);
    }
    let redirected = ask(&mut app, &[KeyEvent::from(KeyCode::Char('4')), KeyEvent::from(KeyCode::Char('x')), enter], "");
    assert!(matches!(redirected, Ok(Decision::Redirect(text)) if text == "The user denied this tool call and said what to do instead: x"));
    let esc_closes_the_note = ask(&mut app, &[KeyEvent::from(KeyCode::Tab), KeyEvent::from(KeyCode::Esc)], "");
    assert!(esc_closes_the_note.is_err() && matches!(app.panel, Some(Panel::Permission { note: None, .. })));
    let allowed = ask(&mut app, &[KeyEvent::from(KeyCode::Tab), enter], "use --release\nand keep logs");
    assert!(matches!(allowed, Ok(Decision::Allow)));
    let steering = app.steering.lock().unwrap().clone();
    assert_eq!(steering.last().map(|(text, ..)| text.as_str()), Some("Note on the tool call I approved: use --release\nand keep logs"));
}

#[test]
fn up_from_the_first_background_row_hands_keys_back_to_the_editor() {
    let home = std::env::temp_dir().join(format!("agent-tui-background-up-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.subagents.lock().unwrap().list.push(Arc::new(crate::agent::subagent::scan_run()));
    app.key(KeyEvent::from(KeyCode::Down));
    assert!(matches!(app.panel, Some(Panel::Agents { row: 1 })));
    app.key(KeyEvent::from(KeyCode::Up));
    app.key(KeyEvent::from(KeyCode::Char('a')));
    assert_eq!(app.editor.text(), "a");
}

#[test]
fn left_and_right_walk_between_the_shells_agents_and_sessions_pills() {
    let home = std::env::temp_dir().join(format!("agent-tui-background-sideways-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let follow_ups = Arc::new(Mutex::new(Vec::new()));
    app.terminals.lock().unwrap().start(&serde_json::json!({"command": "sleep 30"}), &std::env::temp_dir(), None, &follow_ups).unwrap();
    app.subagents.lock().unwrap().list.push(Arc::new(crate::agent::subagent::scan_run()));
    app.key(KeyEvent::from(KeyCode::Down));
    app.key(KeyEvent::from(KeyCode::Right));
    assert!(matches!(app.panel, Some(Panel::Agents { row: 2 })));
    app.key(KeyEvent::from(KeyCode::Left));
    assert!(matches!(app.panel, Some(Panel::Agents { row: 1 })));
    app.started_sessions.push(Peer {
        pid: 1,
        private: false,
        session: "abc".into(),
        title: String::new(),
        cwd: "/repo".into(),
        busy: true,
        started_by: String::new(),
        first_session: String::new(),
        socket: PathBuf::new(),
    });
    app.key(KeyEvent::from(KeyCode::Right));
    app.key(KeyEvent::from(KeyCode::Right));
    assert!(matches!(app.panel, Some(Panel::Agents { row: 3 })));
    app.key(KeyEvent::from(KeyCode::Enter));
    assert!(matches!(app.panel, Some(Panel::Tasks { tab: TaskTab::Sessions, index: 0 })));
    app.key(KeyEvent::from(KeyCode::Tab));
    assert!(matches!(app.panel, Some(Panel::Tasks { tab: TaskTab::Shells, index: 0 })), "Tab wraps from the last tab to the first");
    app.terminals.lock().unwrap().kill_all();
}

#[test]
fn the_scheduled_pill_lists_jobs_and_x_cancels_one() {
    let home = std::env::temp_dir().join(format!("agent-tui-scheduled-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let follow_ups = Arc::new(Mutex::new(Vec::new()));
    crate::tools::cron::wakeup(&app.crons, &serde_json::json!({"delay_seconds": 600, "prompt": "check CI"}), &follow_ups).unwrap();
    app.key(KeyEvent::from(KeyCode::Down));
    app.key(KeyEvent::from(KeyCode::Enter));
    assert!(matches!(app.panel, Some(Panel::Tasks { tab: TaskTab::Scheduled, index: 0 })));
    let Some(Panel::Tasks { tab, index }) = app.panel else { unreachable!() };
    let rows: Vec<String> = tasks_panel(&[], &[], &[], app.crons.lock().unwrap().jobs(), &[], tab, index, 80).iter().map(text).collect();
    assert!(rows[4].starts_with("  → ■ cr-1   in 59"), "{}", rows[4]);
    assert!(rows[4].ends_with("s · check CI"), "{}", rows[4]);
    assert_eq!(rows.last().unwrap(), "  ↑/↓ to select · tab to switch · x to cancel · esc to close");
    app.key(KeyEvent::from(KeyCode::Char('x')));
    assert!(app.crons.lock().unwrap().jobs().is_empty());
}

#[test]
fn cmd_c_copies_the_selection_when_copy_on_select_is_off() {
    let home = std::env::temp_dir().join(format!("agent-tui-cmd-c-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.settings.copy_on_select = false;
    app.layout.width = 40;
    app.editor.set("hello");
    app.input_selection.press(Point { line: 0, column: 2 }, "❯ hello");
    app.input_selection.drag(Point { line: 0, column: 7 }, "❯ hello");
    app.input_selection.release();
    app.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::SUPER));
    assert!(matches!(app.pending_copy, Some(Copied::Hint(_))));
    assert_eq!(app.editor.text(), "hello");
}

#[test]
fn hidden_characters_are_shown_and_copied_as_codes_until_the_setting_or_a_terminal_turns_them_off() {
    let home = std::env::temp_dir().join(format!("agent-tui-hidden-{}", std::process::id()));
    let mut app = test_app(&home);
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    let reply = "run\u{200B}it \u{E0041}👩‍💻";
    app.push(Item::Assistant { text: reply.into(), thinking: String::new() });
    app.push(Item::Tool {
        id: "1".into(),
        name: "Bash".into(),
        input: json!({"command": "ls \u{202E}x"}),
        result: Some(("\u{FEFF}a\nb".into(), false)),
        progress: None,
        started: None,
        calls: Vec::new(),
    });
    app.push(Item::Assistant { text: "```rust\nlet a = 1; // \u{2060}\n```".into(), thinking: String::new() });
    let drawn = |app: &mut App| app.frame(80, 30).0.iter().map(|row| text_in(row, 0, usize::MAX)).collect::<Vec<_>>();
    let rows = drawn(&mut app);
    for shown in ["runU+200Bit U+E0041👩‍💻", "ls U+202Ex", "U+FEFFa", "// U+2060"] {
        assert!(rows.iter().any(|row| row.contains(shown)), "{shown}: {rows:#?}");
    }

    let row = rows.iter().position(|row| row.contains("U+200B")).unwrap() as u16;
    let mouse = |kind, column| MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE };
    let copied = |app: &mut App| {
        while sent.try_recv().is_ok() {}
        app.mouse(mouse(MouseEventKind::Down(MouseButton::Left), 2));
        app.mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 70));
        app.mouse(mouse(MouseEventKind::Up(MouseButton::Left), 70));
        sent.try_iter().filter_map(|line| serde_json::from_str::<Value>(&line).unwrap()["copy"].as_str().map(String::from)).next().unwrap()
    };
    assert_eq!(copied(&mut app), "runU+200Bit U+E0041👩‍💻");

    app.change_setting(Setting::ShowHiddenCharacters, true);
    assert!(drawn(&mut app).iter().all(|row| !row.contains("U+")));
    assert_eq!(copied(&mut app), reply);
    app.change_setting(Setting::ShowHiddenCharacters, true);
    assert!(drawn(&mut app).iter().any(|row| row.contains("U+200B")));

    // An open diff keeps its drawn lines, and a terminal that opts out can attach behind it.
    let file = FileChange { path: "a.rs".into(), diff: "@@ -0,0 +1 @@\n+a\u{200B}b\n".into() };
    app.panel = Some(Panel::Diff { lines: diff::diff_lines(&file), files: vec![file], index: 0, scroll: 0 });
    assert!(drawn(&mut app).iter().any(|row| row.contains("U+200B")));
    app.clients[0].env.insert(hidden::ENV.into(), "0".into());
    assert!(drawn(&mut app).iter().all(|row| !row.contains("U+")));
    app.panel = None;
    assert!(drawn(&mut app).iter().all(|row| !row.contains("U+")));
    assert_eq!(text(&app.setting_value(Setting::ShowHiddenCharacters)), "on  off while AGENT_SHOW_HIDDEN_CHARACTERS=0 is set");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn an_image_with_a_hidden_character_in_its_file_name_keeps_its_thumbnail_and_preview() {
    let home = std::env::temp_dir().join(format!("agent-tui-hidden-image-{}", std::process::id()));
    let mut app = test_app(&home);
    let tag = "[Image #1] /tmp/\u{200E}Whats\u{2}App.png".to_string();
    let asset = thumbnails::ThumbnailAsset { id: 7, path: None, png_base64: Some(String::new()), dimensions: Some((8, 8)) };
    app.attached_images.insert(tag.clone(), asset);
    // Moves the row below the status column in the corner.
    app.push(Item::Assistant { text: "line\n\n".repeat(8), thinking: String::new() });
    app.push(Item::Images(vec![tag.clone()]));
    let (rows, _) = app.frame(80, 30);
    let row = rows.iter().position(|row| text_in(row, 0, usize::MAX).contains("U+200EWhatsApp")).unwrap();
    assert_eq!(app.kitty_placements.iter().map(|image| (image.id, image.row)).collect::<Vec<_>>(), [(7, row)]);
    for kind in [MouseEventKind::Down(MouseButton::Left), MouseEventKind::Up(MouseButton::Left)] {
        app.mouse(MouseEvent { kind, column: 6, row: row as u16, modifiers: KeyModifiers::NONE });
    }
    assert!(matches!(&app.panel, Some(Panel::ImagePreview { tag: shown }) if *shown == tag));
    let screen = app.frame(80, 30).0.iter().map(|row| text_in(row, 0, usize::MAX)).collect::<Vec<_>>().join("\n");
    assert!(screen.contains("Image preview · [Image #1] /tmp/U+200EWhatsApp.png (8×8)"), "{screen}");
    for key in [KeyCode::Enter, KeyCode::Char('q'), KeyCode::Esc] {
        app.panel = Some(Panel::ImagePreview { tag: tag.clone() });
        app.key(KeyCode::Char('x').into());
        assert!(app.panel.is_some(), "another key keeps the preview");
        app.key(key.into());
        assert!(app.panel.is_none(), "{key:?} closes it");
    }
    // O hands the file to the computer the terminal is on.
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    std::fs::create_dir_all(&home).unwrap();
    let file = home.join("picture.png");
    std::fs::write(&file, "png").unwrap();
    app.attached_images.get_mut(&tag).unwrap().path = Some(file);
    app.panel = Some(Panel::ImagePreview { tag: tag.clone() });
    app.key(KeyCode::Char('o').into());
    let opened = sent.try_iter().filter_map(|line| serde_json::from_str::<Value>(&line).unwrap()["open_file"].as_str().map(String::from)).collect::<Vec<_>>();
    assert!(matches!(&opened[..], [url] if url.starts_with("file://") && url.ends_with("picture.png")), "{opened:?}");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn ctrl_c_on_context_windows_goes_back_to_its_settings_row() {
    let home = std::env::temp_dir().join(format!("agent-tui-ctrl-c-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.panel = Some(Panel::ContextWindows { tab: 0, query: Editor::new(), index: 0 });
    app.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(matches!(app.panel, Some(Panel::Settings { row: Setting::ContextWindow, .. })));
}

#[test]
fn question_mark_on_an_empty_prompt_toggles_the_shortcuts_drawer() {
    let home = std::env::temp_dir().join(format!("agent-tui-shortcuts-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.key(KeyEvent::from(KeyCode::Char('?')));
    assert!(app.editor.is_empty() && app.show_shortcuts, "? on an empty prompt opens the inline shortcuts sheet");
    let shown = app.frame(110, 30).0.iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(shown.contains("! for shell mode") && shown.contains("shift+tab cycle permission/plan") && shown.contains("ctrl+v paste images"), "{shown}");
    app.key(KeyEvent::from(KeyCode::Char('?')));
    assert!(!app.show_shortcuts, "second ? closes the inline shortcuts sheet");
    app.key(KeyEvent::from(KeyCode::Char('?')));
    assert!(app.show_shortcuts);
    app.key(KeyEvent::from(KeyCode::Char('a')));
    assert!(!app.show_shortcuts, "typing closes the inline shortcuts sheet");
    app.key(KeyEvent::from(KeyCode::Char('?')));
    assert_eq!(app.editor.text(), "a?");
}

#[test]
fn prompt_suggestion_replaces_the_placeholder_until_dismissed() {
    let home = std::env::temp_dir().join(format!("agent-tui-prompt-suggestion-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.editor.set_ghost(Some("Napisz, w czym mogę pomóc".into()));
    let rows = app.frame(80, 40).0;
    assert_eq!(text(&rows[app.layout.input_top]).trim_end(), "❯ Napisz, w czym mogę pomóc");
    app.key(KeyEvent::from(KeyCode::Esc));
    let rows = app.frame(80, 40).0;
    assert!(text(&rows[app.layout.input_top]).contains("Ask, /command, @file"));
}

#[test]
fn settings_hide_the_editor_and_the_footer() {
    let home = std::env::temp_dir().join(format!("agent-tui-settings-alone-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let screen = |app: &mut App| app.frame(80, 40).0.iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen(&mut app).contains("Ask, /command, @file"));
    app.panel = Some(Panel::Settings { row: Setting::Model, query: None, focus: SettingsFocus::List });
    let shown = screen(&mut app);
    assert!(shown.contains("Settings") && !shown.contains("Ask, /command, @file"), "{shown}");
    assert!(shown.ends_with("esc close"), "{shown}");
    assert!(!app.layout.on_input(app.layout.input_top));
}

#[test]
fn esc_closes_an_empty_mcp_list_and_the_worktrees_list() {
    let home = std::env::temp_dir().join(format!("agent-tui-esc-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.panel = Some(Panel::Mcp { index: 0, confirm: false });
    app.key(KeyEvent::from(KeyCode::Esc));
    assert!(app.panel.is_none());
    let worktrees = vec![crate::worktree::Worktree { path: app.cwd.clone(), branch: "main".into() }];
    app.panel = Some(Panel::Worktrees(WorktreesPanel { confirm: false, index: 0, worktrees, branches: Vec::new(), current: app.cwd.clone() }));
    app.key(KeyEvent::from(KeyCode::Esc));
    assert!(app.panel.is_none());
}

#[test]
fn cmd_shift_b_picks_a_worktree_or_switches_the_checkout_to_a_free_branch() {
    let home = std::env::temp_dir().join(format!("agent-tui-branches-{}", std::process::id()));
    let mut app = test_app(&home);
    let git = |args: &[&str]| assert!(crate::process::command("git").args(args).current_dir(&app.cwd).output().unwrap().status.success(), "git {args:?}");
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.email=a@b.c", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "a"]);
    git(&["branch", "feat"]);
    app.key(KeyEvent::new(KeyCode::Char('B'), KeyModifiers::SUPER | KeyModifiers::SHIFT));
    let branches = match &app.panel {
        Some(Panel::Worktrees(panel)) => panel.branches.clone(),
        _ => Vec::new(),
    };
    app.key(KeyEvent::from(KeyCode::Down));
    app.key(KeyEvent::from(KeyCode::Enter));
    let head = crate::process::command("git").args(["branch", "--show-current"]).current_dir(&app.cwd).output().unwrap();
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(branches, ["feat"]);
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "feat");
    assert!(app.panel.is_none());
}

#[test]
fn enter_on_an_uninstalled_plugin_keeps_the_pending_confirm() {
    let home = std::env::temp_dir().join(format!("agent-tui-plugin-enter-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.panel = Some(Panel::Plugins { index: 0, confirm: true });
    app.key(KeyEvent::from(KeyCode::Enter));
    assert!(matches!(app.panel, Some(Panel::Plugins { confirm: true, .. })));
}

#[test]
fn usage_opens_before_its_session_logs_are_read_and_fills_in_when_they_are() {
    let home = std::env::temp_dir().join(format!("agent-tui-usage-open-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.submit("/usage".into(), false);
    assert!(matches!(app.panel, Some(Panel::SettingsInfo(settings_info::Info { tab: USAGE_TAB, totals: None, .. }))));
    app.handle(Msg::UsageTotals(Box::default()));
    assert!(matches!(app.panel, Some(Panel::SettingsInfo(settings_info::Info { tab: USAGE_TAB, totals: Some(_), .. }))));
}

#[test]
fn alt_up_keeps_the_draft_and_a_gap_in_the_images_does_not_panic() {
    let home = std::env::temp_dir().join(format!("agent-tui-draft-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AA"}, DROPPED_PATH: "/a.png"});

    app.steering.lock().unwrap().push(("queued one".into(), Vec::new(), None));
    app.editor.set("draft");
    app.key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT));
    assert_eq!(app.editor.text(), "draft\n\nqueued one");

    app.settings.mid_turn = "steer".into();
    app.working = Some(Instant::now());
    app.images = vec![Value::Null, image.clone()];
    app.submit("see [Image #2]".into(), false);
    let steering = std::mem::take(&mut *app.steering.lock().unwrap());
    assert_eq!(steering.len(), 1);
    assert_eq!(steering[0].1, [Value::Null, image.clone()]);

    app.images = vec![Value::Null, image.clone()];
    assert_eq!(app.take_images("[Image #1] typed by hand, [Image #2]").0.len(), 1);

    app.editor.set("draft [Image #1]");
    app.images = vec![image.clone()];
    app.steering.lock().unwrap().push(("see [Image #1] [Image #2]".into(), vec![image.clone(), image.clone()], None));
    app.queued_commands.push_back(("then [Image #1]".into(), vec![image], None));
    app.key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT));
    assert_eq!(app.editor.text(), "draft [Image #1]\n\nsee [Image #2] [Image #3]\n\nthen [Image #4]");
    assert_eq!(app.images.len(), 4);
    assert!(app.queued_commands.is_empty() && app.steering.lock().unwrap().is_empty());
}

#[test]
fn pending_messages_say_whether_they_steer_or_wait() {
    let home = std::env::temp_dir().join(format!("agent-tui-pending-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.working = Some(Instant::now());
    app.settings.mid_turn = "steering".into();
    app.submit("now".into(), false);
    app.submit("later".into(), true);
    let rows: Vec<String> = app.frame(40, 20).0.iter().map(text).collect();
    let start = rows.iter().position(|row| row.starts_with("  Steering")).expect("a steering header");
    assert_eq!(rows[start + 1..start + 4], ["❯ now", "  Queued · sent when the turn ends", "❯ later"], "{rows:?}");
}

#[test]
fn long_steering_message_shows_three_rows_and_a_count() {
    let home = std::env::temp_dir().join(format!("agent-tui-long-steer-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.working = Some(Instant::now());
    app.settings.mid_turn = "steering".into();
    app.submit("1\n2\n3\n4\n5".into(), false);
    let rows: Vec<String> = app.frame(40, 30).0.iter().map(text).collect();
    let start = rows.iter().position(|row| row.starts_with("  Steering")).expect("a steering header");
    assert_eq!(rows[start + 1..start + 5], ["❯ 1", "  2", "  3", "  … 2 more lines"], "{rows:?}");
    app.submit("a\nb\nc\nd".into(), false);
    let rows: Vec<String> = app.frame(40, 30).0.iter().map(text).collect();
    let start = rows.iter().position(|row| row == "❯ a").expect("the second message");
    assert_eq!(rows[start..start + 4], ["❯ a", "  b", "  c", "  d"], "{rows:?}");
}

#[test]
fn bracketed_notice_prefix_becomes_the_source() {
    assert_eq!(notice_source("[lsp] Cannot read a.rs"), ("lsp", "Cannot read a.rs"));
    assert_eq!(notice_source("Operation aborted"), ("agent", "Operation aborted"));
}

#[test]
fn a_follow_up_names_its_source_once() {
    assert_eq!(follow_up_head("bt-2", "Background terminal bt-2 \"make\" exited (exit 0) after 19s.\n\nstdout:\nok"), "\"make\" exited (exit 0) after 19s.");
    assert_eq!(follow_up_head("peer:x", "Message from another agent session x:\n\nhi"), "Message from another agent session x:");
}

#[test]
fn a_peer_message_shows_its_sender_place_and_body() {
    let text = "Message from another agent session 122d9a8d in /Users/a/vscode-gpui/.agents/worktrees/m11-layout, not from the user. It cannot approve anything. Reply with SendMessage to `122d9a8d` if it asks for an answer.\n\nLayout done.\nTests pass.\nMerging.\nMore.";
    assert!(matches!(peer_notice(text), Some(Item::Peer { source, text }) if source == "peer 122d9a8d · vscode-gpui/m11-layout" && text == "Layout done.\nTests pass.\nMerging.\nMore."));
    assert!(matches!(peer_notice("Session laptop:def456 (/src/app) went idle."), Some(Item::System { source, text, .. }) if source == "peer laptop:def456 · app" && text == "went idle"));
    assert!(peer_notice("Ran `ls`").is_none());
}

#[test]
fn error_notices_get_the_error_tone() {
    assert!(matches!(notice_tone(r#"API stream error: {"type":"overloaded_error"}. Retrying in 2s."#), Tone::Error));
    assert!(matches!(notice_tone("headroom sync failed: x"), Tone::Error));
    assert!(matches!(notice_tone("Compacting context..."), Tone::Info));
    assert!(matches!(notice_tone("Updated to v9.0.0. Restart agent to use it."), Tone::Updated));
}

#[test]
fn a_failed_mode_rules_download_is_reported_in_the_transcript() {
    let home = std::env::temp_dir().join(format!("agent-modes-fetched-{}", std::process::id()));
    let mut app = test_app(&home);
    app.handle(Msg::ModesFetched(Ok(())));
    let after_success = app.entries.len();
    app.handle(Msg::ModesFetched(Err("Cannot download the ponytail rules from x: offline".into())));
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(app.entries.len(), after_success + 1);
    assert!(matches!(&app.entries.last().unwrap().item, Item::Error(error) if error.ends_with("x: offline")));
}

#[test]
fn a_jump_to_the_bottom_follows_new_output_while_a_finished_selection_is_still_highlighted() {
    let home = std::env::temp_dir().join(format!("agent-tui-follow-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    let add_line = |app: &mut App| {
        app.handle(Msg::ModesFetched(Err("offline".into())));
        app.frame(40, 20);
    };
    for _ in 0..30 {
        add_line(&mut app);
    }
    let mouse = |kind, row, column| MouseEvent { kind, row, column, modifiers: KeyModifiers::NONE };
    app.mouse(mouse(MouseEventKind::Down(MouseButton::Left), 2, 2));
    app.mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 3, 6));
    add_line(&mut app);
    assert!(app.scroll > 0, "a drag in progress holds the view on the text under the mouse");
    app.mouse(mouse(MouseEventKind::Up(MouseButton::Left), 3, 6));
    assert!(app.selection.range().is_some());

    app.key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT));
    add_line(&mut app);
    assert_eq!(app.scroll, 0);
}

#[test]
fn the_transcript_scrollbar_follows_the_mouse_that_holds_it() {
    let home = std::env::temp_dir().join(format!("agent-tui-scrollbar-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    for _ in 0..60 {
        app.handle(Msg::ModesFetched(Err("offline".into())));
    }
    let thumb = |app: &mut App| -> Vec<usize> {
        let rows = app.frame(40, 30).0;
        (0..app.layout.transcript_rows).filter(|&row| text(&rows[row]).ends_with(['╷', '│', '╵', '•', '▗', '▐', '▝'])).collect()
    };
    (app.size, app.git_sidebar_shown) = ((40, 30), 33);
    let left = |app: &mut App, kind: fn(MouseButton) -> MouseEventKind, row: usize, column| {
        app.input(1, Input::Mouse(MouseEvent { kind: kind(MouseButton::Left), row: row as u16, column, modifiers: KeyModifiers::NONE }));
    };
    let bottom = thumb(&mut app);
    let (first, last) = (bottom[0], *bottom.last().unwrap());
    let max_scroll = app.layout.transcript_total - app.layout.transcript_rows;
    assert!(first > 3 && bottom.len() > 1, "{bottom:?}");

    left(&mut app, MouseEventKind::Down, last, 39);
    left(&mut app, MouseEventKind::Drag, last, 20);
    assert_eq!(app.scroll, 0, "holding the thumb still does not scroll");
    left(&mut app, MouseEventKind::Drag, last - 3, 20);
    assert_eq!(thumb(&mut app)[0], first - 3, "the thumb moves with the mouse, also off the bar");
    left(&mut app, MouseEventKind::Drag, last - 2, 45);
    assert_eq!(thumb(&mut app)[0], first - 2, "and over the git sidebar");
    left(&mut app, MouseEventKind::Drag, 0, 39);
    assert_eq!(app.scroll, max_scroll);
    left(&mut app, MouseEventKind::Drag, 29, 39);
    assert_eq!(app.scroll, 0);
    left(&mut app, MouseEventKind::Up, 29, 39);
    left(&mut app, MouseEventKind::Drag, 5, 39);
    assert_eq!(app.scroll, 0, "a released scrollbar stays put");

    left(&mut app, MouseEventKind::Down, 0, 39);
    assert_eq!(app.scroll, max_scroll, "a press off the thumb brings it there");
    left(&mut app, MouseEventKind::Down, 5, 45);
    left(&mut app, MouseEventKind::Drag, 9, 45);
    assert_eq!(app.scroll, max_scroll, "a press on the sidebar lets go of a scrollbar released outside the window");
    assert!(app.selection.range().is_none());
}

#[test]
fn a_scrollbar_is_thicker_under_the_mouse_and_while_it_is_held() {
    let home = std::env::temp_dir().join(format!("agent-tui-thick-scrollbar-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    for _ in 0..60 {
        app.handle(Msg::ModesFetched(Err("offline".into())));
    }
    (app.size, app.git_sidebar_shown) = ((40, 30), 33);
    let bar = |app: &mut App| -> String {
        let rows = app.frame(40, 30).0;
        rows[..app.layout.transcript_rows].iter().filter_map(|row| text(row).chars().last()).filter(|glyph| "╷│╵▗▐▝".contains(*glyph)).collect()
    };
    let mouse = |app: &mut App, kind, row, column| app.input(1, Input::Mouse(MouseEvent { kind, row, column, modifiers: KeyModifiers::NONE }));
    let thin = bar(&mut app);
    let thick = thin.replace('╷', "▗").replace('│', "▐").replace('╵', "▝");
    assert!(thin.starts_with('╷') && thin.ends_with('╵'), "{thin}");

    mouse(&mut app, MouseEventKind::Moved, 5, 39);
    assert_eq!(bar(&mut app), thick);
    mouse(&mut app, MouseEventKind::Moved, 5, 10);
    assert_eq!(bar(&mut app), thin);
    for past_the_frame in [40, 45] {
        mouse(&mut app, MouseEventKind::Moved, 5, 39);
        mouse(&mut app, MouseEventKind::Moved, 5, past_the_frame);
        assert_eq!(bar(&mut app), thin, "column {past_the_frame}");
    }

    let left = MouseButton::Left;
    mouse(&mut app, MouseEventKind::Down(left), 5, 39);
    mouse(&mut app, MouseEventKind::Drag(left), 9, 45);
    assert_eq!(bar(&mut app), thick, "held away from the bar");
    mouse(&mut app, MouseEventKind::Up(left), 9, 45);
    assert_eq!(bar(&mut app), thin);

    mouse(&mut app, MouseEventKind::Down(left), 5, 39);
    mouse(&mut app, MouseEventKind::Moved, 5, 10);
    assert_eq!(bar(&mut app), thin, "a move without the button means the release was missed");
}

#[test]
fn a_selection_stays_on_its_text_when_lines_below_it_fold_away() {
    let home = std::env::temp_dir().join(format!("agent-tui-fold-below-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    app.push(Item::User("https://nlnet.nl/propose/ ogarnij ten wniosek".into()));
    app.push(Item::Error("one".into()));
    app.push(Item::Error("two\nthree\nfour".into()));
    let prompt_row = |rows: &[Line]| rows.iter().position(|row| text(row).contains("ogarnij")).expect("the prompt is drawn");
    let selected = |row: &Line| row.iter().filter(|s| s.style.selected).map(|s| s.text.as_str()).collect::<String>();
    let row = prompt_row(&app.frame(200, 20).0) as u16;
    let mouse = |kind, column| MouseEvent { kind, row, column, modifiers: KeyModifiers::NONE };
    app.mouse(mouse(MouseEventKind::Down(MouseButton::Left), 30));
    app.mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 40));
    let rows = app.frame(200, 20).0;
    assert_eq!(selected(&rows[prompt_row(&rows)]), "arnij ten w");

    app.entries.pop();
    let rows = app.frame(200, 20).0;
    assert_eq!(selected(&rows[prompt_row(&rows)]), "arnij ten w");
}

#[test]
fn a_click_on_the_jump_pill_returns_to_the_bottom() {
    let home = std::env::temp_dir().join(format!("agent-tui-pill-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    for _ in 0..30 {
        app.handle(Msg::ModesFetched(Err("offline".into())));
    }
    let click = |app: &mut App, row: usize, column: usize| {
        app.scroll = 5;
        let rows: Vec<String> = app.frame(80, 20).0.iter().map(text).collect();
        assert_eq!(app.scroll, 5);
        app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), row: row as u16, column: column as u16, modifiers: KeyModifiers::NONE });
        app.mouse(MouseEvent { kind: MouseEventKind::Up(MouseButton::Left), row: row as u16, column: column as u16, modifiers: KeyModifiers::NONE });
        (rows, app.scroll)
    };
    let (rows, _) = click(&mut app, 0, 0);
    let pill = jump_pill();
    let row = rows.iter().position(|row| row.contains(&pill)).expect("the pill is drawn");
    let first = width(&rows[row][..rows[row].find(&pill).unwrap()]);
    let last = first + width(&pill) - 1;
    assert_eq!(click(&mut app, row, first - 1).1, 5, "left of the pill");
    assert_eq!(click(&mut app, row, last + 1).1, 5, "right of the pill");
    assert_eq!(click(&mut app, row, first).1, 0);
    assert_eq!(click(&mut app, row, last).1, 0);
}

#[test]
fn a_click_on_a_shown_editor_row_moves_the_cursor_there() {
    let home = std::env::temp_dir().join(format!("agent-tui-editor-click-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    let draft: Vec<String> = (1..=12).map(|n| format!("l{n}")).collect();
    app.editor.set(&draft.join("\n"));
    let rows: Vec<String> = app.frame(80, 30).0.iter().map(text).collect();
    assert!(!rows.iter().any(|row| row.trim_end() == "  l1"), "12 rows do not fit in the editor: {rows:?}");
    let row = rows.iter().position(|row| row.trim_end() == "  l5").expect("l5 is shown") as u16;
    app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), row, column: 4, modifiers: KeyModifiers::NONE });
    app.mouse(MouseEvent { kind: MouseEventKind::Up(MouseButton::Left), row, column: 4, modifiers: KeyModifiers::NONE });
    app.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert!(app.editor.text().contains("\nl5x\n"), "{}", app.editor.text());
}

#[test]
fn open_todos_keep_a_blank_row_above_the_editor() {
    let home = std::env::temp_dir().join(format!("agent-tui-todo-gap-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    app.todos.lock().unwrap().apply(&json!({"action": "create", "subject": "ship it"})).unwrap();
    let rows: Vec<String> = app.frame(80, 20).0.iter().map(text).collect();
    let todo = rows.iter().position(|row| row.contains("ship it")).expect("todo is shown");
    assert_eq!(rows[todo + 1].trim(), "", "{rows:?}");
    assert!(rows[todo + 2].contains("Ask, /command"), "{rows:?}");
}

#[test]
fn a_drag_outside_the_editor_clamps_to_its_edge_row() {
    let layout = Layout { input_top: 20, input_rows: 3, input_below: 2, ..Layout::default() };
    assert_eq!(layout.input_point(0, 7), Point { line: 4, column: 7 }, "above the editor: its first shown row");
    assert_eq!(layout.input_point(22, 7), Point { line: 2, column: 7 });
    assert_eq!(layout.input_point(40, 7), Point { line: 2, column: 7 }, "below the editor: its last shown row");
}

#[test]
fn status_counts_reads_changed_files_and_commits_ahead_and_behind() {
    let status = "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -3\n1 .M N... 100644 100644 100644 a b src/a.rs\n? new.rs\n";
    assert_eq!(status_counts(status), (2, 2, 3));
    assert_eq!(status_counts("# branch.oid abc\n# branch.head main\n"), (0, 0, 0));
}

#[test]
fn numstat_counts_sums_lines_and_skips_binary_files() {
    assert_eq!(numstat_counts("3\t1\tsrc/a.rs\n-\t-\tlogo.png\n10\t0\tb.rs\n"), (13, 1));
    assert_eq!(numstat_counts(""), (0, 0));
}

#[test]
fn shown_marks_a_turn_that_ended_unseen_and_a_watched_background_task() {
    let home = std::env::temp_dir().join(format!("agent-tui-shown-{}", std::process::id()));
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let (client, _) = crate::api::images::tests::fake_codex_client(&home, &[]);
    let settings = crate::settings::load(&home).unwrap();
    let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
    std::fs::create_dir_all(home.join(".agents/serve")).unwrap();
    let agent = Agent::new(client, &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    let setup = Setup {
        home: home.clone(),
        settings,
        trust_for_run: None,
        thinking_flag: false,
        prompt: None,
        pick_session: false,
        startup_errors: Vec::new(),
        plugin_updates: Vec::new(),
        missing_cwd: None,
        placed: None,
        journal: String::new(),
    };
    let mut app = App::new(&agent, setup, mpsc::channel().0, mpsc::channel().0);

    app.working = Some(Instant::now());
    app.publish_shown();
    assert_eq!(app.shown.state, crate::serve::State::Working);
    app.working = None;
    app.publish_shown();
    assert!(app.shown.unseen, "no terminal saw the turn end");
    let (client, _) = server::Client::fake(1);
    app.add_client(client);
    app.publish_shown();
    assert!(!app.shown.unseen);
    let follow_ups = app.follow_ups.clone();
    app.terminals.lock().unwrap().start(&json!({"command": "sleep 30", "description": "gh pr checks 42 --watch"}), &app.cwd, None, &follow_ups).unwrap();
    app.publish_shown();
    assert_eq!((app.shown.state, app.shown.detail.as_str()), (crate::serve::State::Background, "gh pr checks 42 --watch"), "the turn ended but CI is watched");
    app.session_path = None;
    app.publish_shown();
    let displayed = crate::serve::shown(&home, std::process::id());
    assert_eq!((displayed.state, displayed.detail.as_str()), (crate::serve::State::Background, ""), "private task descriptions never reach the session listing");
    app.terminals.lock().unwrap().kill_all();
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn context_window_accepts_100k_to_1m() {
    assert_eq!(parse_context_window("100k"), Some(100_000));
    assert_eq!(parse_context_window("1M"), Some(1_000_000));
    assert_eq!(parse_context_window("250000"), Some(250_000));
    assert_eq!(parse_context_window("99k"), None);
    assert_eq!(parse_context_window("2m"), None);
    assert_eq!(parse_context_window("lots"), None);
}

#[test]
fn ultracode_counts_only_as_a_whole_word() {
    assert!(super::mentions_ultracode("ultracode: audit src/routes"));
    assert!(super::mentions_ultracode("please UltraCode this"));
    assert!(!super::mentions_ultracode("ultracoder notes"));
}

#[test]
fn the_rewind_panel_asks_what_to_restore_and_restores_the_draft_only_with_the_conversation() {
    let home = std::env::temp_dir().join(format!("agent-tui-rewind-scope-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let points = || vec![RewindPoint { at: 0, text: "first".into(), images: Vec::new() }, RewindPoint { at: 2, text: "second".into(), images: Vec::new() }];
    let pick = |app: &mut App, downs: usize| {
        app.editor.set("");
        app.panel = Some(Panel::Rewind { index: 1, points: points(), option: None });
        app.key(KeyCode::Enter.into());
        for _ in 0..downs {
            app.key(KeyCode::Down.into());
        }
        app.key(KeyCode::Enter.into());
        (app.panel.is_none(), app.editor.text())
    };
    app.panel = Some(Panel::Rewind { index: 1, points: points(), option: None });
    app.key(KeyCode::Enter.into());
    let screen = app.render_panel(app.panel.as_ref().unwrap(), 80, 30).iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen.contains("Rewind to: second") && screen.contains("Restore code, keep the conversation") && screen.contains("Summarize from here"), "{screen}");
    app.key(KeyCode::Esc.into());
    assert!(matches!(app.panel, Some(Panel::Rewind { option: None, .. })), "Esc goes back to the prompts");
    assert_eq!(pick(&mut app, 1), (true, "second".into()), "conversation only puts the prompt back in the editor");
    assert_eq!(pick(&mut app, 2), (true, String::new()), "code only keeps the conversation, so no draft");
    assert_eq!(pick(&mut app, 4), (true, String::new()), "never mind");
    app.push(Item::User("kept".into()));
    let shown = app.entries.len();
    app.handle(Msg::Rewound {
        messages: Vec::new(),
        context_tokens: 0,
        note: rewind_note(RewindScope::Code, Some(RestoredFiles { restored: vec!["a.txt".into()], kept: Vec::new() })),
        entry: Some(0),
        scope: RewindScope::Code,
    });
    assert_eq!(app.entries.len(), shown + 1, "a code-only rewind keeps the transcript");
    assert!(matches!(&app.entries.last().unwrap().item, Item::System { text, .. } if text == "Kept the conversation and restored a.txt."));
}

#[test]
fn rewind_entry_finds_the_chosen_prompt_among_repeats_and_bash_output() {
    let entry = |item: Item| Entry { item, cache: None };
    let user = |text: &str| entry(Item::User(text.into()));
    let entries = [user("go"), entry(Item::Lines(Vec::new())), user("Ran `ls`"), user("go"), user("done?")];
    let point = |at: usize, text: &str| RewindPoint { at, text: text.into(), images: Vec::new() };
    let points = [point(0, "go"), point(2, "go"), point(4, "done?")];
    assert_eq!(rewind_entry(&entries, &points, 0), Some(0));
    assert_eq!(rewind_entry(&entries, &points, 1), Some(3));
}

#[test]
fn an_aborted_skill_prompt_comes_back_as_typed_not_expanded() {
    let home = std::env::temp_dir().join(format!("agent-tui-take-back-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.push(Item::User("/skill:ci-speed a to?".into()));
    let image = json!({"type":"image"});
    app.restore_draft(RewindPoint { at: 0, text: "look".into(), images: vec![image.clone()] });
    assert_eq!((app.editor.take().as_str(), std::mem::take(&mut app.images)), ("look [Image #1]", vec![image]));
    app.take_back(RewindPoint { at: 0, text: "<skill name=\"ci-speed\">body</skill>\n\na to?".into(), images: Vec::new() });
    assert_eq!(app.editor.text(), "/skill:ci-speed a to?");
    assert!(!app.entries.iter().any(|entry| matches!(entry.item, Item::User(_))));
}

#[test]
fn only_notices_after_the_prompt_leave_it_unanswered() {
    let entry = |item: Item| Entry { item, cache: None };
    let prompt = entry(Item::User("go".into()));
    let notice = entry(Item::System { source: "models".into(), text: "retrying".into(), tone: Tone::Info });
    let thinking = entry(Item::Assistant { text: String::new(), thinking: "hm".into() });
    assert!(!answered(&[prompt, entry(Item::Images(Vec::new())), notice]));
    let prompt = entry(Item::User("go".into()));
    assert!(answered(&[prompt, thinking]));
}

#[test]
fn image_slots_put_kept_images_back_under_their_tags() {
    let (two, three) = (json!("png2"), json!("png3"));
    let slots = image_slots("see [Image #2] and [Image #3]", vec![two.clone(), three.clone()]);
    assert_eq!(slots, [Value::Null, two, three]);
}

#[test]
fn a_long_turn_resends_the_progress_bar_before_the_terminal_drops_it() {
    let start = Instant::now();
    assert_eq!(progress_due(false, None, start), None);
    assert_eq!(progress_due(true, None, start), Some(true));
    assert_eq!(progress_due(true, Some(start), start + Duration::from_secs(1)), None);
    assert_eq!(progress_due(true, Some(start), start + PROGRESS_REFRESH), Some(true));
    assert_eq!(progress_due(false, Some(start), start + Duration::from_secs(1)), Some(false));
}

#[test]
fn esc_with_queued_messages_aborts_but_keeps_the_prompt() {
    let home = std::env::temp_dir().join(format!("agent-tui-esc-queued-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.push(Item::User("go".into()));
    app.working = Some(Instant::now());
    app.steering.lock().unwrap().push(("then this".into(), Vec::new(), None));

    app.key(KeyEvent::from(KeyCode::Esc));

    assert!(app.abort.load(Ordering::Relaxed));
    assert!(!app.retract, "the prompt the steering builds on would go back to the editor");
}

#[test]
fn send_now_delivers_everything_waiting() {
    let home = std::env::temp_dir().join(format!("agent-tui-send-now-{}", std::process::id()));
    let ctrl_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL);
    let app_with = |queued: &[&str], tool: Option<&str>| {
        let mut app = test_app(&home);
        std::fs::remove_dir_all(&home).ok();
        app.settings.mid_turn = "queued".into();
        app.working = Some(Instant::now());
        app.queued_commands.extend(queued.iter().map(|text| (text.to_string(), vec![json!({"type": "image", DROPPED_PATH: "/a.png"})], None)));
        if let Some(name) = tool {
            app.agent_event(Event::ToolStart { id: "1".into(), name: name.into(), input: json!({}) });
        }
        app
    };
    let steered = |app: &App| app.steering.lock().unwrap().iter().map(|(text, _, _)| text.clone()).collect::<Vec<_>>();
    let state = |app: &App| (app.abort.load(Ordering::Relaxed), app.background_request.load(Ordering::Relaxed));

    let mut app = app_with(&["one", "two"], None);
    app.editor.set("draft");
    app.key(ctrl_enter);
    assert_eq!(steered(&app), ["one", "two", "draft"]);
    assert_eq!(app.steering.lock().unwrap()[0].1, [json!({"type": "image", DROPPED_PATH: "/a.png"})], "an image stays with its text");
    assert!(app.queued_commands.is_empty() && app.editor.is_empty() && !app.retract);
    assert_eq!(state(&app), (true, false));

    for tool in ["Bash", "Agent"] {
        let mut app = app_with(&["one"], Some(tool));
        app.key(ctrl_enter);
        assert_eq!((steered(&app), state(&app)), (vec!["one".into()], (false, true)), "{tool} keeps running in the background");
    }

    let mut app = app_with(&["one"], Some("WebFetch"));
    app.key(ctrl_enter);
    assert_eq!(state(&app), (true, false));

    let mut app = app_with(&["one", "!ls", "two"], Some("Bash"));
    app.key(ctrl_enter);
    assert_eq!((steered(&app), app.queued_commands.len(), state(&app)), (vec!["one".into()], 2, (true, false)), "a command needs the turn to end");

    let mut app = app_with(&["one"], None);
    app.editor.set("!ls");
    app.key(ctrl_enter);
    assert_eq!((app.queued_commands.len(), state(&app)), (2, (false, false)), "a shell draft only joins the queue");

    let mut app = app_with(&[], None);
    app.key(ctrl_enter);
    assert_eq!(state(&app), (false, false), "nothing waits");
}

#[test]
fn ctrl_b_asks_for_the_background_only_while_a_command_or_subagent_runs() {
    let home = std::env::temp_dir().join(format!("agent-tui-ctrl-b-{}", std::process::id()));
    let ctrl_b = KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL);
    for (tool, id, moves) in [(None, "", false), (Some("Read"), "1", false), (Some("Bash"), "user-bash-1", false), (Some("Bash"), "1", true), (Some("Agent"), "1", true)] {
        let mut app = test_app(&home);
        std::fs::remove_dir_all(&home).ok();
        app.working = Some(Instant::now());
        app.editor.set("draft");
        if let Some(name) = tool {
            app.agent_event(Event::ToolStart { id: id.into(), name: name.into(), input: json!({}) });
        }
        app.key(ctrl_b);
        assert_eq!(app.background_request.load(Ordering::Relaxed), moves, "{tool:?} {id}");
        assert_eq!(app.hint.as_ref().unwrap().0, if moves { MOVING_TO_BACKGROUND } else { NOTHING_TO_MOVE });
        assert_eq!(app.editor.text(), "draft");
    }
}

#[test]
fn ctrl_alt_letters_run_no_shortcut_because_windows_reports_altgr_so() {
    let home = std::env::temp_dir().join(format!("agent-tui-ctrl-alt-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    // Something for every shortcut to act on: a killed word, a history entry, a tool row.
    app.editor.remember("earlier");
    app.editor.set("draft two");
    app.key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    app.agent_event(Event::ToolStart { id: "1".into(), name: "Bash".into(), input: json!({}) });
    let state = |app: &App| {
        (
            (app.settings.thinking.clone(), app.settings.speed.clone(), format!("{:?}", *app.permission_mode.lock().unwrap())),
            (app.expanded, app.quit, app.ctrl_x, app.background_request.load(Ordering::Relaxed), app.abort.load(Ordering::Relaxed)),
            (app.panel.is_some(), app.transcript_nav.active, app.pending_chord.is_some(), app.hint.is_some(), app.stashed_draft.is_some()),
        )
    };
    let before = state(&app);
    for (working, text) in [(true, "draft "), (true, ""), (false, "draft "), (false, "")] {
        app.working = working.then(Instant::now);
        app.editor.set(text);
        let cursor = app.editor.text_with_cursor();
        // Ctrl+J is a line break, which some terminals send with Alt.
        for letter in ('a'..='z').filter(|letter| *letter != 'j') {
            app.key(KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL | KeyModifiers::ALT));
            assert_eq!(app.editor.text_with_cursor(), cursor, "Ctrl+Alt+{letter}");
            assert_eq!(state(&app), before, "Ctrl+Alt+{letter}");
        }
    }
}

#[test]
fn ctrl_x_ctrl_s_sends_now_even_after_an_auto_mode_denial() {
    let home = std::env::temp_dir().join(format!("agent-tui-send-now-chord-{}", std::process::id()));
    let ctrl = |letter| KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL);
    for denied in [false, true] {
        let mut app = test_app(&home);
        std::fs::remove_dir_all(&home).ok();
        app.working = Some(Instant::now());
        app.ctrl_x = denied;
        app.editor.set("draft");
        if !denied {
            app.key(ctrl('x'));
        }
        app.key(ctrl('s'));
        assert_eq!(app.steering.lock().unwrap().len(), 1);
        assert!(app.abort.load(Ordering::Relaxed) && app.stashed_draft.is_none());
    }
}

#[test]
fn reload_refuses_before_interrupting_an_unsaved_or_queued_turn() {
    let home = std::env::temp_dir().join(format!("agent-tui-reload-guard-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.session_path = None;
    app.working = Some(Instant::now());
    assert!(app.check_reload().unwrap_err().contains("not saved"));
    app.session_path = Some(home.join("session.jsonl").display().to_string());
    app.queued_commands.push_back(("/help".into(), Vec::new(), None));
    assert!(app.check_reload().unwrap_err().contains("Alt+Up"));
    app.submit("/reload".into(), false);
    assert!(!app.abort.load(Ordering::Relaxed));
    assert_eq!(app.queued_commands.len(), 1);
    app.queued_commands.clear();
    app.steering.lock().unwrap().push(("wait for this".into(), Vec::new(), None));
    assert!(app.check_reload().unwrap_err().contains("Alt+Up"));
    app.steering.lock().unwrap().clear();
    assert!(app.check_reload().is_ok());
}

#[test]
fn reload_restarts_the_same_session_with_its_model_effort_mode_trust_and_starter() {
    let home = std::env::temp_dir().join(format!("agent-tui-reload-{}", std::process::id()));
    let cwd = Path::new("/repo");
    let mut settings = crate::settings::load(&home).unwrap();
    (settings.model, settings.thinking, settings.permission_mode) = ("claude-opus-5-5".into(), "high".into(), Mode::FullAccess);
    settings.trusted_projects.push(crate::agent::prompt::trust_root(cwd).display().to_string());

    let root = crate::agent::prompt::trust_root(cwd);
    for grant in [None, Some(Path::new("/another-repository"))] {
        assert!(!crate::parse_args(worker::reload_args("abc123", &settings, cwd, grant, None, false, "")).unwrap().trust);
    }
    let options = crate::parse_args(worker::reload_args("abc123", &settings, cwd, Some(&root), Some("studio:def456"), false, "Reloaded v1.2.3")).unwrap();

    assert!(options.serve && options.trust);
    assert!(matches!(&options.resume, Some(crate::Resume::Id(id)) if id == "abc123"));
    assert_eq!((options.model.as_deref(), options.thinking.as_deref(), options.permission_mode), (Some("claude-opus-5-5"), Some("high"), Some(Mode::FullAccess)));
    assert_eq!((options.started_by.as_deref(), options.placed.as_deref()), (Some("studio:def456"), Some("Reloaded v1.2.3")));
    let delegated = |delegated| crate::parse_args(worker::reload_args("abc123", &settings, cwd, None, Some("studio:def456"), delegated, "")).unwrap().delegated;
    assert_eq!((delegated(true), delegated(false)), (true, false));
}

#[test]
fn an_idle_session_unloads_unless_start_session_started_it_or_the_setting_is_off() {
    let home = std::env::temp_dir().join(format!("agent-tui-unload-{}", std::process::id()));
    let mut app = test_app(&home);
    let _ = std::fs::remove_dir_all(&home);
    let half_hour = Some(Duration::from_secs(30 * 60));
    assert_eq!(app.unload_after(), half_hour);
    app.started_by = Some("orch1".into());
    assert_eq!(app.unload_after(), None);
    app.delegated = true;
    assert_eq!(app.unload_after(), half_hour);
    app.settings.unload_idle_sessions_after_minutes = 0;
    assert_eq!(app.unload_after(), None);

    // The wait does not start while an agent works, also after the turn that started it.
    assert!(!app.background_running());
    let agent = Arc::new(crate::agent::subagent::scan_run());
    app.subagents.lock().unwrap().list.push(agent.clone());
    assert!(app.working.is_none() && app.background_running());
    agent.state.lock().unwrap().result = Some(Ok("done".into()));
    assert!(!app.background_running());
}

#[test]
#[cfg(unix)]
fn reload_mid_turn_interrupts_the_turn_and_runs_next() {
    let home = std::env::temp_dir().join(format!("agent-tui-reload-mid-turn-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.session_path = Some("/tmp/session.jsonl".into());
    app.working = Some(Instant::now());

    app.submit("/reload".into(), false);

    assert!(app.abort.load(Ordering::Relaxed));
    assert!(app.queued_commands.is_empty());
    assert!(matches!(app.deferred_commands.front(), Some(Command::Reload { .. })));
}

#[test]
fn reload_keeps_the_server_while_a_message_typed_during_the_update_waits() {
    let home = std::env::temp_dir().join(format!("agent-tui-reload-waiting-{}", std::process::id()));
    let mut app = test_app(&home);
    app.steering.lock().unwrap().push(("typed during the download".into(), Vec::new(), None));
    app.handle(Msg::Reload(crate::process::command("true")));
    assert!(!app.quit && app.reload.is_none());
    app.steering.lock().unwrap().clear();
    app.handle(Msg::Reload(crate::process::command("true")));
    let _ = std::fs::remove_dir_all(&home);
    assert!(app.quit && app.reload.is_some());
}

#[test]
fn back_moves_the_terminal_to_the_session_that_started_this_one() {
    let home = std::env::temp_dir().join(format!("agent-tui-back-{}", std::process::id()));
    let mut app = test_app(&home);
    let (client, lines) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);

    app.submit("/back".into(), false);
    assert!(matches!(&app.entries.last().unwrap().item, Item::System { text, .. } if text == "No session started this one."));

    app.started_by = Some("orch1".into());
    // peers::list skips this test's own pid, so the starter is a live child process.
    let mut sleeper = crate::process::command("sleep").arg("30").spawn().unwrap();
    let starter = sleeper.id();
    let cards = crate::agent::peers::dir(&home);
    std::fs::create_dir_all(&cards).unwrap();
    std::fs::write(cards.join(format!("{starter}.json")), json!({"pid": starter, "session": "s1", "first_session": "orch1"}).to_string()).unwrap();
    let socket = crate::serve::socket(&home, starter);
    std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
    std::fs::write(socket, "").unwrap();
    app.submit("/back".into(), false);
    sleeper.kill().unwrap();
    sleeper.wait().unwrap();
    std::fs::remove_dir_all(&home).ok();
    let attach = json!({"attach": starter}).to_string();
    assert!(lines.try_iter().any(|line| line == attach));
    assert!(app.clients.is_empty());
}

#[test]
fn the_slash_menu_names_skills_skill_colon_name_at_the_start_and_mid_text() {
    let home = std::env::temp_dir().join(format!("agent-tui-skill-menu-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.skills = vec![Skill {
        name: "code-review".into(),
        description: "Review".into(),
        path: home.join("SKILL.md"),
        model_invocable: true,
        shadows: None,
        source: None,
        arguments: Vec::new(),
        argument_hint: None,
    }];
    let names = |app: &App| app.menu_matches().into_iter().map(|m| m.0).filter(|name| name.contains("code-review")).collect::<Vec<_>>();

    app.editor.set("/skill:co");
    assert_eq!(names(&app), ["skill:code-review"]);
    app.editor.set("fix the bug /co");
    assert_eq!(names(&app), ["skill:code-review"]);
    app.accept_skill("skill:code-review");
    assert_eq!(app.editor.text(), "/skill:code-review fix the bug ");
}

#[test]
fn dollar_colon_and_hash_open_skill_snippet_and_pull_request_menus_with_a_dim_tail() {
    let home = std::env::temp_dir().join(format!("agent-tui-sigil-menus-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("SKILL.md"), "---\nname: code-review\n---\nReview the diff.\n").unwrap();
    app.skills = vec![Skill {
        name: "code-review".into(),
        description: "Review".into(),
        path: home.join("SKILL.md"),
        model_invocable: true,
        shadows: None,
        source: None,
        arguments: Vec::new(),
        argument_hint: None,
    }];

    app.editor.set("please $co");
    assert_eq!(app.completion_tail().as_deref(), Some("de-review"));
    app.key(KeyCode::Tab.into());
    assert_eq!(app.editor.text(), "/skill:code-review please ");

    app.editor.set("first :code");
    assert_eq!(app.completion_tail().as_deref(), Some("-review"));
    app.key(KeyCode::Tab.into());
    assert_eq!(app.editor.text(), "first Review the diff.");

    app.editor.set("");
    app.key(KeyCode::Char('#').into());
    assert_eq!(app.pull_requests, Some(Vec::new()), "the first # starts the gh listing");
    app.handle(Msg::PullRequests(vec![("#12".into(), "Fix login · open".into()), ("#7".into(), "Docs · merged".into())]));
    app.key(KeyCode::Char('1').into());
    assert_eq!(app.menu_matches().into_iter().map(|m| m.0).collect::<Vec<_>>(), ["#12"]);
    assert_eq!(app.completion_tail().as_deref(), Some("2"));
    app.key(KeyCode::Char(' ').into());
    assert_eq!(app.pull_requests, None, "a closed menu forgets the list");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn slash_git_opens_a_sidebar_that_takes_the_keys_and_shows_a_file_diff() {
    let home = std::env::temp_dir().join(format!("agent-tui-git-sidebar-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let key = |app: &mut App, code: KeyCode| app.key(KeyEvent::new(code, KeyModifiers::NONE));

    assert_eq!(app.git_sidebar_columns(200), 0);
    app.submit("/git".into(), false);
    assert!(app.git_sidebar.open && app.git_sidebar.focused);
    assert_eq!(app.git_sidebar_columns(200), 33);
    assert_eq!(app.git_sidebar_columns(100), 0, "a narrow terminal keeps its columns for the session");

    let file = git_sidebar::Changed { path: "src/main.rs".into(), status: " M".into(), lines: Some((4, 1)) };
    let checkout =
        |branch: &str, files: Vec<git_sidebar::Changed>| git_sidebar::Checkout { repo: "app".into(), branch: branch.into(), path: home.clone(), linked: branch != "main", created: None, files };
    app.git_sidebar_read(vec![checkout("main", vec![file.clone()]), checkout("feat", Vec::new())]);
    let lines: Vec<String> = app.git_sidebar_view(6).iter().map(text).collect();
    assert!(lines[1].contains("app main") && lines[1].trim_end().ends_with('1'), "{lines:?}");
    assert!(lines[2].contains("M src/main.rs") && lines[2].contains("+4 -1"), "{lines:?}");
    assert!(lines[3].contains("app feat") && lines[3].contains("clean"), "{lines:?}");

    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    let change = |diff: &str| FileChange { path: "src/main.rs".into(), diff: diff.into() };
    app.git_diff_drawn(home.clone(), change("@@ -1 +1 @@\n-a\n+b\n"), Vec::new(), true);
    assert!(matches!(&app.panel, Some(Panel::Diff { files, .. }) if files[0].path == "src/main.rs"));
    if let Some(Panel::Diff { scroll, .. }) = app.panel.as_mut() {
        *scroll = 1;
    }
    app.git_diff_drawn(home.clone(), change("@@ -1 +1 @@\n-a\n+c\n"), Vec::new(), true);
    assert!(matches!(&app.panel, Some(Panel::Diff { files, scroll: 1, .. }) if files[0].diff.contains("+c")), "a refresh keeps the scroll");
    let other = git_sidebar::Changed { path: "README.md".into(), status: "??".into(), lines: None };
    app.git_sidebar_read(vec![checkout("main", vec![other, file.clone()]), checkout("feat", Vec::new())]);
    assert_eq!(app.git_sidebar.index, 2, "the selection follows its file to its new row");
    key(&mut app, KeyCode::Esc);
    assert!(app.panel.is_none() && app.git_sidebar.focused, "Esc closes the diff first");
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.git_sidebar_view(6).iter().map(text).filter(|line| line.contains("src/main.rs")).count(), 0, "Enter folds a checkout");
    key(&mut app, KeyCode::Esc);
    assert!(!app.git_sidebar.focused && app.git_sidebar.open);
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(app.editor.text(), "q", "an unfocused sidebar leaves the keys to the editor");
    app.submit("/git".into(), false);
    key(&mut app, KeyCode::Char('q'));
    assert!(!app.git_sidebar.open);
}

#[test]
fn back_and_forward_walk_the_conversations_and_subagents_shown() {
    let home = std::env::temp_dir().join(format!("agent-tui-nav-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (commands, sent) = mpsc::channel();
    app.commands = commands;
    let open = |app: &mut App, id: &str| {
        app.handle(Msg::Resumed { id: id.into(), path: Some(id.into()), messages: vec![], context_tokens: 0, spent: Spent::default(), notice: None, accounts: Default::default() });
        app.record_place();
    };
    // The session a step asks for, which the worker then opens.
    let step = |app: &mut App, code, modifiers| {
        app.key(KeyEvent::new(code, modifiers));
        app.record_place();
        sent.try_iter().find_map(|command| if let Command::Resume(id) = command { Some(id) } else { None })
    };
    let back = |app: &mut App| step(app, KeyCode::Left, KeyModifiers::ALT | KeyModifiers::SHIFT);
    let forward = |app: &mut App| step(app, KeyCode::Char('l'), KeyModifiers::ALT);
    for id in ["a", "b", "c"] {
        open(&mut app, id);
    }
    app.editor.set("a draft");
    app.view_run(Some(Arc::new(crate::agent::subagent::scan_run())));
    app.record_place();

    assert_eq!(back(&mut app), None);
    assert!(app.viewed.is_none() && app.session_id == "c", "the subagent was one place");
    assert_eq!(back(&mut app).as_deref(), Some("b"));
    assert_eq!(back(&mut app), None, "a step waits for the session it opens");
    open(&mut app, "b");
    assert_eq!(step(&mut app, KeyCode::Char('h'), KeyModifiers::ALT).as_deref(), Some("a"));
    open(&mut app, "a");
    assert_eq!(forward(&mut app).as_deref(), Some("b"));
    open(&mut app, "b");
    assert_eq!(forward(&mut app).as_deref(), Some("c"));
    // Deleted meanwhile: it leaves the history, and the next step goes past it.
    app.handle(Msg::Done(Err("No session c".into())));
    app.record_place();
    assert_eq!(app.session_id, "b");
    assert_eq!(forward(&mut app), None);
    assert!(app.viewed.is_none());
    open(&mut app, "d");
    assert_eq!(forward(&mut app), None, "a new destination drops what was ahead");
    assert_eq!(app.editor.text(), "a draft");

    app.session_path = None;
    assert_eq!(back(&mut app), None, "a private conversation cannot be opened again");
    app.session_path = Some("d".into());
    app.panel = Some(Panel::Todos { index: 0 });
    app.record_place();
    app.panel = None;
    assert_eq!(back(&mut app).as_deref(), Some("b"), "a panel is no place");
    open(&mut app, "b");
    for n in 0..150 {
        open(&mut app, &format!("s{n}"));
    }
    let mut steps = 0;
    while let Some(id) = back(&mut app) {
        open(&mut app, &id);
        steps += 1;
    }
    assert_eq!((steps, app.session_id.as_str()), (99, "s50"));
}

#[test]
fn f_in_the_git_sidebar_shows_the_folder_or_the_file_but_not_a_replaced_folder() {
    let home = std::env::temp_dir().join(format!("agent-tui-git-reveal-{}", std::process::id()));
    let mut app = test_app(&home);
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    let repo = home.join("repo");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/a b.rs"), "").unwrap();
    app.submit("/git".into(), false);
    let changed = |path: &str| git_sidebar::Changed { path: path.into(), status: " M".into(), lines: None };
    let checkout = git_sidebar::Checkout {
        repo: "app".into(),
        branch: "main".into(),
        path: repo.clone(),
        linked: false,
        created: git_sidebar::created(&repo),
        files: vec![changed("src/a b.rs"), changed("src/old/gone.rs"), changed("src/")],
    };
    app.git_sidebar_read(vec![checkout]);
    let reveal = |app: &mut App, row: usize, key: char| {
        while sent.try_recv().is_ok() {}
        app.git_sidebar.index = row;
        app.key(KeyEvent::from(KeyCode::Char(key)));
        let request = sent.try_recv().ok().map(|line| serde_json::from_str::<Value>(&line).unwrap());
        request.map(|request| (PathBuf::from(request["reveal"].as_str().unwrap()), request["select"] == true))
    };

    assert_eq!(reveal(&mut app, 0, 'f'), Some((repo.clone(), false)));
    assert_eq!(reveal(&mut app, 1, 'f'), Some((repo.join("src/a b.rs"), true)));
    assert_eq!(reveal(&mut app, 2, 'f'), Some((repo.join("src"), true)), "a deleted file shows the nearest folder left");
    assert_eq!(reveal(&mut app, 3, 'f'), Some((repo.join("src"), true)));
    app.handle(Msg::TerminalFailed("No desktop".into()));
    assert!(app.hint.as_ref().is_some_and(|(text, _)| text == "No desktop"));

    (app.keymap, _) = keybindings::Keymap::parse(r#"{"git:reveal": "o"}"#);
    assert_eq!(reveal(&mut app, 0, 'f'), None);
    assert!(reveal(&mut app, 0, 'o').is_some());
    app.git_sidebar.focused = false;
    assert_eq!(reveal(&mut app, 0, 'o'), None);
    assert_eq!(app.editor.text(), "o", "its key types while the prompt has the keys");
    app.git_sidebar.focused = true;

    app.git_sidebar.checkouts.as_mut().unwrap()[0].created = Some(SystemTime::UNIX_EPOCH);
    assert_eq!(reveal(&mut app, 0, 'o'), None, "another folder took its place");
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(reveal(&mut app, 1, 'o'), None);
    assert!(app.hint.as_ref().is_some_and(|(text, _)| text.ends_with("was removed or replaced")));
}

#[test]
fn turning_a_profile_on_or_off_and_slash_reload_skills_read_skills_from_disk_again() {
    let home = std::env::temp_dir().join(format!("agent-tui-reload-skills-{}", std::process::id()));
    let mut app = test_app(&home);
    let add_skill = |name: &str| {
        let dir = home.join(".agents/skills").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), format!("---\nname: {name}\ndescription: d\n---\nbody")).unwrap();
    };
    let loaded = |app: &App, name: &str| app.skills.iter().any(|skill| skill.name == name);
    app.settings.skill_profiles.insert("web".into(), vec!["late".into()]);

    add_skill("late");
    assert!(!loaded(&app, "late"));
    app.submit("/profile:web".into(), false);
    assert!(loaded(&app, "late"), "turning a profile on reloads the skills");

    add_skill("later");
    app.submit("/reload-skills".into(), false);
    std::fs::remove_dir_all(&home).ok();
    assert!(loaded(&app, "later"));
}

#[test]
fn login_and_nested_editors_own_the_cursor_and_leave_the_draft_intact() {
    let home = std::env::temp_dir().join(format!("agent-579-panel-input-{}", std::process::id()));
    let mut app = test_app(&home);
    app.settings.code_mode = true;
    app.submit("/login".into(), false);
    let (rows, cursor) = app.frame(80, 24);
    let screen = rows.iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen.contains("Login:") && !screen.contains("Ask, /command") && !screen.contains("? shortcuts"), "{screen}");
    assert_eq!(cursor, None);
    assert_eq!(app.layout.input_rows, 0);
    app.key(KeyCode::Esc.into());
    app.editor.set("unfinished draft");
    app.selecting_input = true;
    app.panel = Some(Panel::Headroom { row: Setting::HeadroomUrl, input: Editor::from_text("https://example.org") });
    let (rows, cursor) = app.frame(80, 24);
    let (x, y) = cursor.unwrap();
    assert_eq!(text(&rows[y as usize]), "  ⌕ https://example.org");
    assert_eq!(x as usize, line_width(&rows[y as usize]));
    assert!(!app.selecting_input && app.layout.input_rows == 0);
    assert!(!rows.iter().any(|line| text(line).contains("unfinished draft") || text(line).starts_with("code")));
    app.key(KeyCode::Esc.into());
    app.key(KeyCode::Esc.into());
    let (rows, cursor) = app.frame(80, 24);
    assert!(text(&rows[cursor.unwrap().1 as usize]).contains("unfinished draft"));
    assert_eq!(app.editor.text(), "unfinished draft");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn memory_panel_edits_selected_instructions_and_opens_the_project_memory_index() {
    use crate::settings::ContextSource;
    let home = std::env::temp_dir().join(format!("agent-memory-panel-files-{}", std::process::id()));
    let mut app = test_app(&home);
    let project = app.cwd.clone();
    std::fs::create_dir(project.join(".git")).unwrap();
    let claude = project.join(".claude");
    std::fs::create_dir_all(&claude).unwrap();
    let instructions = claude.join("CLAUDE.md");
    std::fs::write(&instructions, "!Existing instructions\r\n").unwrap();
    app.settings.context_source = ContextSource::Claude;
    app.submit("/memory".into(), false);
    let screen = |app: &mut App| app.frame(120, 25).0.iter().map(text).collect::<Vec<_>>().join("\n").replace('\\', "/");
    let menu = screen(&mut app);
    assert!(menu.contains(".claude/CLAUDE.md") && menu.contains("Claude Code project memory folder"));
    assert!(!menu.contains("AGENTS.md"));
    for key in [KeyCode::Down, KeyCode::Down, KeyCode::Enter] {
        app.key(key.into());
    }
    assert!(screen(&mut app).contains("!Existing instructions"));
    app.paste("New instructions\n");
    let save = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    app.key(save);
    assert_eq!(std::fs::read_to_string(instructions).unwrap(), "New instructions\r\n!Existing instructions\r\n");
    app.key(KeyCode::Esc.into());
    app.settings.context_source = ContextSource::Agents;
    app.open_memory();
    let menu = screen(&mut app);
    assert!(menu.contains("AGENTS.md") && menu.contains("Project memory folder"));
    assert!(!menu.contains("CLAUDE.md"));
    for key in [KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Enter, KeyCode::Enter] {
        app.key(key.into());
    }
    app.paste("remember this");
    let file = project.join(".agents/memory/MEMORY.md");
    assert!(!file.exists());
    app.key(save);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "remember this");
    app.key(KeyCode::Enter.into());
    app.paste("outdated ");
    std::fs::write(&file, "newer note").unwrap();
    app.key(save);
    assert!(screen(&mut app).contains("File changed on disk"));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "newer note");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn memory_panel_lists_files_imported_by_instructions() {
    use crate::settings::ContextSource;
    let home = std::env::temp_dir().join(format!("agent-memory-panel-imports-{}", std::process::id()));
    let mut app = test_app(&home);
    let project = app.cwd.clone();
    std::fs::create_dir(project.join(".git")).unwrap();
    std::fs::create_dir(project.join("docs")).unwrap();
    std::fs::write(project.join("AGENTS.md"), "See @docs/rules.md, @docs/style.md and @../outside.md").unwrap();
    std::fs::write(project.join("docs/rules.md"), "Rules, then @more.md").unwrap();
    std::fs::write(project.join("docs/more.md"), "More rules").unwrap();
    std::fs::write(project.join("docs/style.md"), "Style").unwrap();
    std::fs::write(home.join("outside.md"), "Outside").unwrap();
    app.settings.context_source = ContextSource::Agents;
    app.open_memory();
    let screen = |app: &mut App| app.frame(120, 25).0.iter().map(text).collect::<Vec<_>>().join("\n").replace('\\', "/");
    let menu = screen(&mut app);
    for row in ["├─ @docs/rules.md", "│  └─ @more.md", "└─ @docs/style.md"] {
        assert!(menu.contains(row), "{row}: {menu}");
    }
    assert!(!menu.contains("@outside.md"), "{menu}");
    for key in [KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Enter] {
        app.key(key.into());
    }
    assert!(screen(&mut app).contains("Rules, then @more.md"));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_paste_tag_previews_its_text_and_a_double_click_expands_it() {
    let home = std::env::temp_dir().join(format!("agent-tui-paste-preview-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let screen = |app: &mut App, width| app.frame(width, 40).0.iter().map(text).collect::<Vec<_>>();
    let long: Vec<String> = (1..=9).map(|n| format!("line {n}")).collect();
    app.paste(&long.join("\n"));
    let rows = screen(&mut app, 80);
    let preview = &rows[app.layout.input_top - 9..app.layout.input_top];
    assert!(preview[1].contains("│ line 1 ") && preview[6].contains("│ line 6 ") && preview[7].contains("│ … 3 more lines "), "{preview:#?}");
    assert!(preview[8].contains("╰─ paste again or double-click the tag to expand ─╯"), "{preview:#?}");
    assert!(preview.iter().all(|row| render::width(row) == render::width(&preview[0])), "{preview:#?}");
    assert!(screen(&mut app, 30).iter().all(|row| render::width(row) <= 30));
    // A lower screen shows fewer lines, and one under 4 rows no box.
    let low = |app: &mut App, height| app.frame(80, height).0.iter().map(text).collect::<String>();
    assert!(low(&mut app, 7).contains("… 8 more lines"));
    assert!(!low(&mut app, 3).contains("line 1"));

    // A terminal that draws "│", "─" and "╭" two columns wide.
    let (mut wide, _lines) = server::Client::fake(1);
    wide.ambiguous_wide = true;
    app.add_client(wide);
    let rows = screen(&mut app, 80);
    let boxed: Vec<_> = rows.iter().filter(|row| ["╭─", "│ ", "╰─"].iter().any(|start| row.trim_start().starts_with(start))).collect();
    assert!(boxed.len() >= 9 && boxed.iter().any(|row| row.contains("paste again")), "{rows:#?}");
    let preview = &boxed[boxed.len() - 9..];
    assert!(preview.iter().all(|row| render::width(row.trim()) == render::width(preview[0].trim())), "{preview:#?}");
    assert!(rows.iter().all(|row| render::width(row) <= 80), "{rows:#?}");
    app.settings.glyphs = "unicode".into();
    assert!(screen(&mut app, 80)[app.layout.input_top - 1].contains("╰─ paste again or double-click the tag to expand ─╯"));
    app.settings.glyphs = "ascii".into();
    let rows = screen(&mut app, 80);
    assert!(rows[app.layout.input_top - 1].contains("+- paste again or double-click the tag to expand -+"), "{rows:#?}");
    assert!(rows.iter().all(|row| row.is_ascii()), "{rows:#?}");
    app.settings.glyphs = "auto".into();
    app.clients.clear();

    app.editor.insert(" then");
    assert!(!screen(&mut app, 80).iter().any(|row| row.contains("paste again")), "the preview goes once typing moves on");

    let row = app.layout.input_top as u16;
    let double_click = |app: &mut App, column| {
        for kind in [MouseEventKind::Down(MouseButton::Left), MouseEventKind::Up(MouseButton::Left)].repeat(2) {
            app.mouse(MouseEvent { kind, row, column, modifiers: KeyModifiers::NONE });
        }
    };
    double_click(&mut app, 31);
    assert!(app.editor.text().starts_with("[Pasted"), "a double-click after the tag leaves it");
    double_click(&mut app, 5);
    assert_eq!(app.editor.text(), format!("{} then", long.join("\n")));
    assert_eq!(app.input_selected_text(), "");
}

#[test]
fn ctrl_s_stashes_and_restores_draft_with_pastes_and_images_and_ctrl_g_requests_editor() {
    let home = std::env::temp_dir().join(format!("agent-tui-stash-{}", std::process::id()));
    let mut app = test_app(&home);
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    app.editor.insert("check ");
    app.editor.paste("line1\nline2\nline3\nline4");
    app.attach(Ok(json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "abc"}})));
    assert!(app.editor.text().contains("[Pasted text #1 +4 lines]"));
    assert!(app.editor.text().contains("[Image #1]"));

    // Ctrl+G asks the attached terminal to open the expanded prompt text.
    app.key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
    let req: Value = serde_json::from_str(&sent.try_recv().unwrap()).unwrap();
    let edit_text = req["edit"]["text"].as_str().unwrap();
    assert!(edit_text.contains("line1\nline2\nline3\nline4") && edit_text.contains("[Image #1]"), "{edit_text}");

    // Ctrl+S stashes the draft (with pastes and images) and shows the modes hint.
    app.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert!(app.editor.is_empty());
    assert!(app.images.is_empty());
    assert!(app.modes().iter().map(|s| s.text.as_str()).collect::<String>().contains("stashed draft (ctrl+s)"));

    // Ctrl+S on an empty editor restores the draft with its paste and image intact.
    app.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert!(app.editor.text().contains("[Pasted text #1 +4 lines]"));
    assert!(app.editor.text().contains("[Image #1]"));
    assert_eq!(app.images.len(), 1);
    assert_eq!(app.editor.expanded_text(), "check line1\nline2\nline3\nline4[Image #1] ");

    // Stash again, send a quick prompt, and verify the draft auto-restores.
    app.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    app.editor.insert("quick question");
    app.key(KeyCode::Enter.into());
    assert!(app.editor.text().contains("[Pasted text #1 +4 lines]"));
    assert_eq!(app.images.len(), 1);

    // Msg::Edited replaces the editor text with the external editor's result.
    app.handle(Msg::Edited { id: 1, text: Some("from external editor".into()), path: None, unchanged_fast: false, error: None });
    assert_eq!(app.editor.text(), "from external editor");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn init_command_expands_builtin_prompt_and_memory_e_opens_external_editor() {
    let home = std::env::temp_dir().join(format!("agent-tui-init-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    let (commands, sent_cmds) = mpsc::channel();
    app.commands = commands;
    let (client, sent_term) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);

    app.submit("/init focus on tests".into(), false);
    let Ok(Command::Prompt(prompt, ..)) = sent_cmds.try_recv() else { panic!("/init sent no Prompt command") };
    assert!(prompt.contains("AGENTS.md") && prompt.contains("focus on tests"), "{prompt}");

    // /memory -> Down to User instructions -> `e` asks the terminal to open the file in $EDITOR.
    app.open_memory();
    app.key(KeyCode::Down.into());
    app.key(KeyCode::Char('e').into());
    let req: Value = serde_json::from_str(&sent_term.try_recv().unwrap()).unwrap();
    assert!(req["edit"]["path"].as_str().is_some_and(|p| p.ends_with("AGENTS.md")), "{req}");

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn transcript_select_mode_scrollback_dump_editor_and_raw_mode() {
    let home = std::env::temp_dir().join(format!("agent-tui-nav-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    app.push(Item::User("hello world".into()));
    app.push(Item::Assistant { text: "answer paragraph".into(), thinking: String::new() });
    let _ = app.frame(80, 24);

    // Enter transcript mode with Ctrl+T, dump to scrollback with `[`, open in editor with `v`, exit with `q`.
    app.key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL));
    assert!(app.transcript_nav.active);
    app.key(KeyCode::Char('[').into());
    let req: Value = serde_json::from_str(&sent.try_recv().unwrap()).unwrap();
    let dump = req["dump_scrollback"].as_str().unwrap();
    assert!(dump.contains("hello world") && dump.contains("answer paragraph"), "{dump}");

    app.key(KeyCode::Char('v').into());
    let req: Value = serde_json::from_str(&sent.try_recv().unwrap()).unwrap();
    assert_eq!(req["edit"]["readonly"], true);
    assert!(req["edit"]["text"].as_str().unwrap().contains("answer paragraph"));

    app.key(KeyCode::Char('q').into());
    assert!(!app.transcript_nav.active);

    // `/raw` toggles raw mouse capture off and on.
    app.submit("/raw".into(), false);
    assert!(app.raw_mode);
    let req: Value = serde_json::from_str(&sent.try_recv().unwrap()).unwrap();
    assert_eq!(req["raw_mouse"], true);

    app.submit("/raw".into(), false);
    assert!(!app.raw_mode);
    let req: Value = serde_json::from_str(&sent.try_recv().unwrap()).unwrap();
    assert_eq!(req["raw_mouse"], false);

    let _ = std::fs::remove_dir_all(&home);
}

/// The text of the newest row, a notice or an error.
fn said(app: &App) -> String {
    match &app.entries.last().unwrap().item {
        Item::System { text, .. } | Item::Error(text) => text.clone(),
        _ => panic!("the newest row is neither a notice nor an error"),
    }
}

#[test]
fn statusline_picks_items_takes_a_command_and_resets() {
    let home = std::env::temp_dir().join(format!("agent-tui-statusline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    let saved = || crate::settings::load(&home).unwrap();
    let corner = |app: &App| app.corner().iter().map(text).collect::<Vec<_>>().join("\n");
    app.git.branch = Some("orchard".into());
    app.context_tokens = 1;
    app.session_usage = vec![crate::agent::usage::ModelTotal { model: app.settings.model.clone(), requests: vec![crate::agent::usage::Request { billed: Some(1.25), ..Default::default() }] }];
    for item in statusline::DEFAULT_ITEMS {
        let before = corner(&app);
        app.submit(format!("/statusline toggle {item}"), false);
        assert!(!saved().status_items.contains(&item.to_string()));
        assert_ne!(corner(&app), before, "{item} is still shown");
    }
    app.submit("/statusline toggle clock".into(), false);
    assert_eq!(said(&app), "Unknown status item `clock`. Valid: cwd, git, model, context, cost.");
    app.submit("/statusline command echo pears".into(), false);
    assert_eq!(saved().status_line_command, "echo pears");
    app.submit("/statusline".into(), false);
    assert!(said(&app).contains("Command: echo pears"), "{}", said(&app));
    app.submit("/statusline reset".into(), false);
    assert_eq!((saved().status_items, saved().status_line_command), (statusline::DEFAULT_ITEMS.iter().map(|item| item.to_string()).collect::<Vec<_>>(), String::new()));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn keybindings_opens_the_file_and_reads_it_back_with_warnings_once_the_editor_closes() {
    let home = std::env::temp_dir().join(format!("agent-tui-keybindings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    app.submit("/keybindings".into(), false);
    let request: Value = serde_json::from_str(&sent.try_recv().unwrap()).unwrap();
    let path = home.join(".agents/keybindings.json");
    assert_eq!(request["edit"]["path"], path.display().to_string());
    std::fs::write(&path, r#"{"chat:stashDraft": "ctrl+shift+t", "chat:nothing": "ctrl+k"}"#).unwrap();
    assert!(!app.keymap.is_overridden(keybindings::Action::ChatStashDraft));
    let start = app.entries.len();
    app.handle(Msg::Edited { id: 1, text: None, path: Some(path.display().to_string()), unchanged_fast: false, error: None });
    assert!(app.keymap.is_overridden(keybindings::Action::ChatStashDraft));
    let notices: Vec<&str> = app.entries[start..].iter().filter_map(|entry| if let Item::System { text, .. } = &entry.item { Some(text.as_str()) } else { None }).collect();
    assert!(notices.iter().any(|text| text.contains("unknown action `chat:nothing`")) && notices.last().unwrap().starts_with("Reloaded"), "{notices:?}");
    assert_eq!(notices.iter().any(|text| text.contains("is intercepted by Windows Terminal by default.")), cfg!(windows), "{notices:?}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn terminal_setup_reads_the_attached_terminal_and_writes_only_after_apply() {
    let home = std::env::temp_dir().join(format!("agent-tui-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    let mut ask = |env: &[(&str, &str)], command: &str| {
        app.clients.clear();
        app.add_client(server::Client::fake_with_env(1, env).0);
        app.typing_client = Some(1);
        app.submit(command.into(), false);
        said(&app)
    };
    for (variable, terminal) in [("ALACRITTY_LOG", "Detected Alacritty."), ("ALACRITTY_SOCKET", "Detected Alacritty."), ("VSCODE_IPC_HOOK_CLI", "Detected Code."), ("ZED_TERM", "Detected Zed.")] {
        let answer = ask(&[(variable, "1")], "/terminal-setup");
        assert!(answer.starts_with(terminal) && answer.contains("Run `/terminal-setup apply`"), "{variable}: {answer}");
    }
    let answer = ask(&[("TERM_PROGRAM", "Apple_Terminal")], "/terminal-setup apply");
    assert!(answer.contains("Use Option as Meta key"), "{answer}");
    let keymap = home.join(".config/zed/keymap.json");
    assert!(!keymap.exists(), "nothing is written before apply");
    assert!(ask(&[("ZED_TERM", "1")], "/terminal-setup apply").starts_with("Added Shift+Enter binding"));
    let written = std::fs::read_to_string(&keymap).unwrap();
    assert!(written.contains("shift-enter") && written.contains("terminal::SendText"), "{written}");
    assert!(ask(&[("ZED_TERM", "1")], "/terminal-setup apply").contains("already configured"));
    assert_eq!(std::fs::read_to_string(&keymap).unwrap(), written);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn transcript_mode_moves_and_selects_with_vim_keys() {
    let home = std::env::temp_dir().join(format!("agent-tui-nav-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    for text in ["first prompt", "second prompt"] {
        app.push(Item::User(text.into()));
        app.push(Item::Assistant { text: "one two three".into(), thinking: String::new() });
    }
    let _ = app.frame(80, 24);
    let press = |app: &mut App, keys: &str| {
        for ch in keys.chars() {
            app.key(KeyEvent::new(KeyCode::Char(ch), if ch.is_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE }));
        }
    };
    let copied = |app: &mut App| {
        press(app, "y");
        serde_json::from_str::<Value>(&sent.try_recv().unwrap()).unwrap()["copy"].as_str().unwrap().to_string()
    };
    let line = |app: &mut App| {
        let at = app.layout.transcript_total - 1 - app.transcript_nav.line;
        app.transcript_line(at).iter().map(|span| span.text.as_str()).collect::<String>()
    };

    // { and } step between the prompts, j and k between lines.
    app.key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL));
    assert!(app.transcript_nav.active);
    press(&mut app, "{");
    assert!(line(&mut app).contains("second prompt"));
    press(&mut app, "{");
    assert!(line(&mut app).contains("first prompt"));
    press(&mut app, "}");
    assert!(line(&mut app).contains("second prompt"));
    let prompt = app.transcript_nav.line;
    press(&mut app, "jk");
    assert_eq!(app.transcript_nav.line, prompt);
    // y without a selection takes the line; V selects whole lines.
    assert!(copied(&mut app).contains("second prompt"));
    while !line(&mut app).contains("one two three") {
        press(&mut app, "j");
    }
    press(&mut app, "V");
    assert_eq!(copied(&mut app), format!("{CIRCLE} one two three"));
    // V and k take whole lines, however fast the keys come.
    press(&mut app, "Vkkk");
    let rows = copied(&mut app);
    assert!(rows.contains("second prompt") && rows.contains("one two three") && !rows.contains("first prompt"), "{rows}");
    press(&mut app, "jjj");
    // w and b move by word, h and l by column; s and Space start a selection there.
    press(&mut app, &"h".repeat(80));
    let row = line(&mut app);
    let word = |text: &str| row[..row.find(text).unwrap()].chars().count();
    while app.transcript_nav.col < word("two") {
        press(&mut app, "w");
    }
    assert_eq!(app.transcript_nav.col, word("two"));
    for start in ["s", " "] {
        press(&mut app, start);
        press(&mut app, "wh");
        assert_eq!(copied(&mut app).trim(), "two");
        press(&mut app, "lb");
        if app.transcript_nav.col != word("two") {
            press(&mut app, "b");
        }
        assert_eq!(app.transcript_nav.col, word("two"));
    }
    app.key(KeyCode::Esc.into());
    assert!(!app.transcript_nav.active);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn ctrl_z_suspends_the_terminal_and_on_windows_undoes() {
    let home = std::env::temp_dir().join(format!("agent-tui-ctrl-z-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    let (client, sent) = server::Client::fake(1);
    app.add_client(client);
    app.typing_client = Some(1);
    app.editor.insert("draft");
    let ctrl_z = |more: KeyModifiers| KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL | more);
    app.key(ctrl_z(KeyModifiers::NONE));
    if cfg!(windows) {
        assert_eq!(app.editor.text(), "");
        assert!(sent.try_recv().is_err());
    } else {
        assert_eq!(serde_json::from_str::<Value>(&sent.try_recv().unwrap()).unwrap(), json!({"suspend": true}));
        assert_eq!(app.editor.text(), "draft");
        app.key(ctrl_z(KeyModifiers::ALT));
        assert!(sent.try_recv().is_err(), "Ctrl+Alt+Z is another key");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn prompt_suggestion_renders_as_dim_ghost_and_tab_accepts_or_esc_dismisses() {
    let home = std::env::temp_dir().join(format!("agent-tui-suggest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    app.handle(Msg::Suggestion("run the tests".into()));
    assert_eq!(app.editor.ghost(), Some("run the tests"));
    assert_eq!(app.editor.text(), "");

    // Esc dismisses the ghost suggestion.
    app.key(KeyCode::Esc.into());
    assert_eq!(app.editor.ghost(), None);

    // Tab accepts the ghost suggestion into the editor.
    app.handle(Msg::Suggestion("run the tests".into()));
    app.key(KeyCode::Tab.into());
    assert_eq!(app.editor.text(), "run the tests");
    assert_eq!(app.editor.ghost(), None);

    // Setting prompt_suggestions = false ignores incoming suggestions.
    app.editor.set("");
    app.settings.prompt_suggestions = false;
    app.handle(Msg::Suggestion("ignored".into()));
    assert_eq!(app.editor.ghost(), None);

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn vim_mode_toggle_esc_to_normal_and_motions_and_operators() {
    let home = std::env::temp_dir().join(format!("agent-tui-vim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    app.submit("/vim".into(), false);
    assert_eq!(app.settings.editor_mode, "vim");
    assert!(app.modes().iter().map(|s| s.text.as_str()).collect::<String>().contains("-- INSERT --"));

    app.editor.insert("alpha beta gamma");
    // Esc enters NORMAL mode instead of triggering rewind hint.
    app.key(KeyCode::Esc.into());
    assert_eq!(app.editor.vim_mode(), editor::VimMode::Normal);
    assert!(app.modes().iter().map(|s| s.text.as_str()).collect::<String>().contains("-- NORMAL --"));

    // 0 moves to start, dw deletes "alpha", u undoes, dd deletes line.
    app.key(KeyCode::Char('0').into());
    app.key(KeyCode::Char('d').into());
    app.key(KeyCode::Char('w').into());
    assert_eq!(app.editor.text(), " beta gamma");
    app.key(KeyCode::Char('u').into());
    assert_eq!(app.editor.text(), "alpha beta gamma");
    app.key(KeyCode::Char('d').into());
    app.key(KeyCode::Char('d').into());
    assert_eq!(app.editor.text(), "");
    app.key(KeyCode::Char('p').into());
    assert_eq!(app.editor.text(), "alpha beta gamma");

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn mode_indicators_render_in_top_right_corner_not_under_editor() {
    let home = std::env::temp_dir().join(format!("agent-tui-corner-modes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut app = test_app(&home);
    app.settings.permission_mode = Mode::AcceptEdits;
    app.settings.code_mode = true;
    let (lines, _) = app.frame(120, 24);
    let top: String = lines.iter().take(10).map(text).collect::<Vec<_>>().join("\n");
    let bottom: String = lines.iter().skip(lines.len().saturating_sub(4)).map(text).collect::<Vec<_>>().join("\n");
    assert!(top.contains("accept edits") && top.contains("code"), "expected indicators in top-right corner:\n{top}");
    assert!(!bottom.contains("accept edits") && !bottom.contains("code"), "expected no mode indicators under editor:\n{bottom}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn mcp_import_project_reloads_only_this_project_and_requires_approval() {
    let home = std::env::temp_dir().join(format!("agent-mcp-import-project-{}", std::process::id()));
    let mut app = test_app(&home);
    let config = json!({"mcpServers":{"global":{"command":"ignore"}},"projects":{
        app.cwd.to_string_lossy().as_ref():{"mcpServers":{"local":{"command":"node"}}},
        "other":{"mcpServers":{"other":{"command":"ignore"}}}
    }});
    std::fs::write(home.join(".claude.json"), config.to_string()).unwrap();
    std::fs::write(app.cwd.join(".mcp.json"), r#"{"mcpServers":{"shared":{"command":"original"}}}"#).unwrap();
    std::fs::create_dir_all(app.cwd.join(".codex")).unwrap();
    std::fs::write(app.cwd.join(".codex/config.toml"), "[mcp_servers.shared]\ncommand='duplicate'\n[mcp_servers.tools]\ncommand='tools'\ncwd='bin'").unwrap();
    let target = app.cwd.join(".agents/mcp.json");
    app.submit("/mcp import".into(), false);
    assert!(!target.exists());
    app.submit("/mcp import project".into(), false);
    let shown = app.frame(120, 30).0.iter().map(text).collect::<Vec<_>>().join("\n");
    for expected in ["0 selected", "[ ] local", "Claude Code", "Codex", "Already configured"] {
        assert!(shown.contains(expected), "{shown}");
    }
    app.key(KeyCode::Enter.into());
    app.key(KeyCode::Char('a').into());
    app.key(KeyCode::Esc.into());
    assert!(app.panel.is_none());
    assert!(!target.exists());
    app.submit("/mcp import project".into(), false);
    app.key(KeyCode::Down.into());
    app.key(KeyCode::Char(' ').into());
    assert!(matches!(&app.panel, Some(Panel::McpImport { import, .. }) if import.count() == 0));
    app.key(KeyCode::Char('a').into());
    app.key(KeyCode::Up.into());
    app.key(KeyCode::Char(' ').into());
    app.key(KeyCode::Enter.into());
    let (servers, error) = app.mcp.list();
    assert_eq!(error, None);
    assert_eq!(servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["shared", "tools"]);
    assert!(servers.iter().all(|s| s.approval.is_some()));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(target).unwrap()).unwrap();
    assert_eq!(saved, json!({"mcpServers":{"tools":{"command":"tools","cwd":"bin"}}}));
    assert!(!home.join(".agents/mcp.json").exists());
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn startup_keeps_the_first_keys_and_literal_cursor_text() {
    let mut out = Vec::new();
    setup_screen(&mut out).unwrap();
    assert!(!out.windows(4).any(|s| s == b"\x1b[6n"));
    let home = std::env::temp_dir().join(format!("agent-terminal-{}", std::process::id()));
    let mut app = test_app(&home);
    app.frame(90, 25);
    assert!(app.editor.text().is_empty());
    app.key(KeyCode::Char('界').into());
    app.paste("[5;2R");
    assert_eq!(app.editor.text(), "界[5;2R");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn memory_lists_the_snapshot_and_grants_only_the_selected_import() {
    let home = std::env::temp_dir().join(format!("agent-panel-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("CLAUDE.md"), "@skill.md").unwrap();
    std::fs::write(home.join("skill.md"), "skill body").unwrap();
    let mut app = test_app(&home);
    std::fs::remove_file(home.join("CLAUDE.md")).unwrap();
    app.open_memory();
    for _ in 0..15 {
        app.key(KeyCode::Down.into());
    }
    app.key(KeyCode::Enter.into());
    app.key(KeyCode::Down.into());
    let screen = app.frame(120, 30).0.iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen.contains("needs approval") && screen.contains("skill.md") && screen.contains("CLAUDE.md"), "{screen}");
    app.key(KeyCode::Char('a').into());
    assert_eq!(app.instructions.lock().unwrap().approval_count(), 1);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn mcp_panel_shows_sources_and_keeps_connection_values_hidden() {
    let home = std::env::temp_dir().join(format!("agent-mcp-panel-{}", std::process::id()));
    let app = test_app(&home);
    let screen = || app.mcp_panel(&0, &false, 120).iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen().contains("Checked ~/.agents/mcp.json"));
    std::fs::write(app.cwd.join(".mcp.json"), r#"{"mcpServers":{"playwright":{"command":"npx","args":["private-argument"],"env":{"TOKEN":"private-token"}}}}"#).unwrap();
    app.mcp.sync(&[], &[]);
    let shown = screen();
    assert!(shown.contains("playwright") && shown.contains(".mcp.json") && shown.contains("space to approve"), "{shown}");
    assert!(!shown.contains("private-"));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn mcp_panel_shows_project_errors_alongside_personal_servers_and_redacts_http_targets() {
    let home = std::env::temp_dir().join(format!("agent-review-mcp-{}", std::process::id()));
    let app = test_app(&home);
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    let config = json!({"mcpServers":{
        "personal":{"url":"https://user:private-password@example.org/private-path?key=private-value","enabled":false},
        "other":{"url":"https://example.net/private-path?key=private-value","enabled":false}
    }});
    std::fs::write(home.join(".agents/mcp.json"), config.to_string()).unwrap();
    std::fs::write(app.cwd.join(".mcp.json"), "{").unwrap();
    app.mcp.sync(&[], &[]);
    let screen = app.mcp_panel(&0, &false, 120).iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen.contains("personal") && screen.contains("example.net") && screen.contains(".mcp.json") && screen.contains("EOF"), "{screen}");
    assert!(!screen.contains("private-") && !screen.contains("user:"), "{screen}");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn clipboard_requests_follow_the_typing_terminal_and_number_only_successful_images() {
    let home = std::env::temp_dir().join(format!("agent-tui-clipboard-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (a, first) = server::Client::fake(1);
    let (b, second) = server::Client::fake(2);
    app.add_client(a);
    app.add_client(b);
    let requests = |lines: &mpsc::Receiver<String>| {
        lines.try_iter().filter_map(|s| serde_json::from_str::<Value>(&s).ok()).filter(|v| v.get("paste_image").is_some() || v.get("copy").is_some()).collect::<Vec<_>>()
    };
    let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    app.input(1, Input::Key(paste));
    assert_eq!(requests(&first), [json!({"paste_image":true})]);
    assert!(requests(&second).is_empty());
    app.handle(Msg::Image { id: 1, paste: None, image: Err("No image in the clipboard".into()) });
    assert_eq!(app.hint.as_ref().unwrap().0, "No image in the clipboard");
    assert!(app.editor.is_empty());
    for _ in 0..2 {
        app.input(2, Input::Key(paste));
        assert_eq!(requests(&second), [json!({"paste_image":true})]);
        let image = wire::decode_image(&json!({"data":crate::image::base64(&crate::image::tests::PIXEL)}));
        app.handle(Msg::Image { id: 2, paste: None, image });
    }
    assert_eq!(app.editor.text(), "[Image #1] [Image #2] ");
    let paths: Vec<PathBuf> = app.images.iter().map(|image| image[DROPPED_PATH].as_str().unwrap().into()).collect();
    assert_ne!(paths[0], paths[1]);
    assert!(paths.iter().all(|path| std::fs::read(path).unwrap() == crate::image::tests::PIXEL), "{paths:?}");
    app.input(1, Input::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::SUPER)));
    assert!(requests(&first).is_empty());
    app.copy_selection("zażółć");
    assert_eq!(requests(&first), [json!({"copy":"zażółć"})]);
    assert!(requests(&second).is_empty());
    app.handle(Msg::TerminalCopied);
    assert_eq!(app.hint.as_ref().unwrap().0, "Copied selection");
}

/// An app whose one terminal reads its own clipboard, and the numbers of the silent reads the session asked it for.
fn silent_paste_app(name: &str) -> (App, impl Fn() -> Vec<u64>) {
    let home = std::env::temp_dir().join(format!("agent-tui-{name}-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (mut client, lines) = server::Client::fake(1);
    client.silent_paste = true;
    app.add_client(client);
    let asked = move || {
        let requests = lines.try_iter().filter_map(|line| serde_json::from_str::<Value>(&line).ok()).filter(|request| request["paste_image"] == true);
        requests.map(|request| request["silent"].as_u64().unwrap()).collect()
    };
    (app, asked)
}

fn paste(app: &mut App, text: &str) {
    app.handle(Msg::Input(1, Input::Paste(text.into())));
}

fn press(app: &mut App, code: KeyCode) {
    app.handle(Msg::Input(1, Input::Key(code.into())));
}

fn screenshot() -> Result<Value, String> {
    wire::decode_image(&json!({"data": crate::image::base64(&crate::image::tests::PIXEL)}))
}

#[test]
fn an_empty_paste_attaches_the_clipboard_image_and_says_nothing_without_one() {
    let (mut app, asked) = silent_paste_app("silent-paste");
    paste(&mut app, " ");
    assert_eq!((app.editor.text().as_str(), asked()), (" ", vec![]), "whitespace is text");
    paste(&mut app, "");
    assert_eq!(asked(), [1]);
    app.handle(Msg::SilentImage(1, Err("Cannot run xclip".into())));
    assert!(app.hint.is_none() && app.images.is_empty());

    app.input_selection.press(Point { line: 0, column: 2 }, "❯ hello");
    app.input_selection.drag(Point { line: 0, column: 5 }, "❯ hello");
    paste(&mut app, "");
    assert!(app.input_selection.range().is_some(), "the selection stays until an image is there");
    app.handle(Msg::SilentImage(2, screenshot()));
    app.handle(Msg::SilentImage(2, screenshot()));
    assert_eq!((app.editor.text().as_str(), app.images.len()), (" [Image #1] ", 1));
    assert!(app.input_selection.range().is_none());

    // The user's own Ctrl+V reports its error while an empty paste still waits, and does not end that wait.
    paste(&mut app, "");
    app.handle(Msg::Image { id: 1, paste: None, image: Err("No image in the clipboard".into()) });
    assert_eq!(app.hint.as_ref().unwrap().0, "No image in the clipboard");
    app.handle(Msg::SilentImage(3, screenshot()));
    assert_eq!(app.images.len(), 2);
}

#[test]
fn an_empty_paste_asks_only_a_terminal_that_can_answer_and_only_for_the_main_prompt() {
    let (mut app, asked) = silent_paste_app("silent-paste-focus");
    app.panel = Some(Panel::Worktrees(WorktreesPanel { confirm: false, index: 0, worktrees: Vec::new(), branches: Vec::new(), current: PathBuf::new() }));
    paste(&mut app, "");
    app.panel = None;
    app.editor.set("!ls");
    paste(&mut app, "");
    app.editor.set("");
    app.git_sidebar.focused = true;
    paste(&mut app, "");
    app.git_sidebar.focused = false;
    assert!(asked().is_empty());
    let (older, lines) = server::Client::fake(2);
    app.add_client(older);
    app.handle(Msg::Input(2, Input::Paste(String::new())));
    assert!(lines.try_iter().all(|line| !line.contains("paste_image")) && asked().is_empty());
    paste(&mut app, "");
    assert_eq!(asked(), [1]);
}

#[test]
fn an_empty_paste_attaches_nothing_until_the_prompt_that_esc_took_back_is_there() {
    let (mut app, asked) = silent_paste_app("silent-paste-retract");
    let (commands, sent) = mpsc::channel();
    app.commands = commands;
    let point = || RewindPoint { at: 0, text: "go".into(), images: Vec::new() };
    for (answer, draft) in [(Some(point()), "go"), (None, "")] {
        app.push(Item::User("go".into()));
        app.working = Some(Instant::now());
        press(&mut app, KeyCode::Esc);
        app.handle(Msg::Done(Ok(String::new())));
        assert!(sent.try_iter().any(|command| matches!(command, Command::Retract)));
        paste(&mut app, "");
        assert!(asked().is_empty(), "the image would take the place of the prompt");
        app.handle(Msg::Retracted(answer));
        assert_eq!(app.editor.text(), draft);
        app.editor.set("");
        paste(&mut app, "");
        assert_eq!(asked().len(), 1);
    }
}

#[test]
fn a_panel_a_shell_command_or_a_sent_prompt_cancels_the_pending_clipboard_read() {
    let (mut app, asked) = silent_paste_app("silent-paste-cancel");
    type Cancel = (&'static str, fn(&mut App));
    let cancels: [Cancel; 15] = [
        ("a panel", |app| app.open_history()),
        ("a ! command", |app| press(app, KeyCode::Char('!'))),
        ("a ! command pasted as a tag", |app| {
            paste(app, "!echo a\necho b\necho c\necho d");
            assert!(app.editor.text().starts_with("[Pasted text #"));
        }),
        ("a fresh conversation", |app| app.handle(Msg::Agent(Event::SessionStarted { id: "fresh".into(), path: None }))),
        ("a panel that closed again", |app| {
            app.handle(Msg::Input(1, Input::Key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))));
            assert!(app.panel.is_some());
            press(app, KeyCode::Esc);
            assert!(app.panel.is_none());
        }),
        ("a ! that was deleted again", |app| {
            press(app, KeyCode::Char('!'));
            press(app, KeyCode::Backspace);
        }),
        ("a sent prompt", |app| {
            app.editor.set("hello");
            press(app, KeyCode::Enter);
        }),
        ("a command run from the menu", |app| {
            app.editor.set("/hotk");
            press(app, KeyCode::Enter);
        }),
        ("a draft put away", |app| {
            app.editor.set("draft");
            app.toggle_stash_draft();
        }),
        ("a draft taken back", |app| app.toggle_stash_draft()),
        ("a prompt taken back from the queue", |app| {
            app.steering.lock().unwrap().push(("queued".into(), Vec::new(), None));
            app.handle(Msg::Input(1, Input::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT))));
            assert_eq!(app.editor.text(), "queued");
        }),
        ("Esc on a sent prompt that is still to come back", |app| {
            app.retract = true;
            app.handle(Msg::Redraw(1));
            app.retract = false;
        }),
        ("an edit undone", |app| {
            app.editor.insert("x");
            app.editor.undo();
        }),
        ("Ctrl+C in an empty prompt", |app| app.ctrl_c()),
        ("a cleared prompt", |app| {
            app.editor.set("draft");
            app.ctrl_c();
        }),
    ];
    for (what, cancel) in cancels {
        paste(&mut app, "");
        let number = *asked().last().expect(what);
        cancel(&mut app);
        app.handle(Msg::SilentImage(number, screenshot()));
        assert!(app.images.is_empty() && !app.editor.text().contains("[Image"), "{what}");
        app.panel = None;
        app.editor.set("");
        // A later paste waits for its own answer, not for the cancelled one.
        paste(&mut app, "");
        app.handle(Msg::SilentImage(number, screenshot()));
        assert!(app.images.is_empty(), "{what}");
        app.handle(Msg::SilentImage(number + 1, screenshot()));
        assert_eq!(std::mem::take(&mut app.images).len(), 1, "{what}");
        app.editor.set("");
        asked();
    }
}
