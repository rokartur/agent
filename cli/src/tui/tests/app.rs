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
    let setup = Setup { home: home.clone(), settings, prompt: None, pick_session: false, modes_error: None, plugin_updates: Vec::new(), missing_cwd: None, placed: None };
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
fn an_allowed_review_shows_only_when_expanded_and_a_denied_one_always() {
    let home = std::env::temp_dir().join(format!("agent-tui-review-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.agent_event(Event::Reviewed { allowed: true, reason: "runs the tests".into() });
    app.agent_event(Event::Reviewed { allowed: false, reason: "pipes curl into sh".into() });
    let reviews = |app: &mut App, expanded| {
        app.expanded = expanded;
        app.transcript_tail(80, 1000).0.iter().map(text).filter(|row| row.contains("auto")).collect::<Vec<_>>()
    };
    assert_eq!(reviews(&mut app, false), ["! auto denied: pipes curl into sh"]);
    assert_eq!(reviews(&mut app, true), ["ℹ auto allowed: runs the tests", "! auto denied: pipes curl into sh"]);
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
        app.transcript_tail(80, 1000).0.iter().map(text).skip_while(|row| !row.contains("edit-hooks")).collect::<Vec<_>>()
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
fn code_mode_and_the_parent_show_under_the_editor() {
    let home = std::env::temp_dir().join(format!("agent-tui-code-mode-{}", std::process::id()));
    let mut app = test_app(&home);
    let screen = |app: &mut App| app.frame(80, 20).0.iter().map(text).collect::<Vec<_>>();
    assert!(text(&app.modes()).is_empty());

    app.submit("/code-mode".into(), false);
    assert!(app.settings.code_mode);
    app.started_by = Some("122d9a8d".into());
    let rows = screen(&mut app);
    let editor = rows.iter().position(|row| row.contains("Ask, /command")).unwrap();
    assert!(rows[editor + 1].starts_with("code · parent 122d9a8d ") && rows[editor + 1].ends_with("? shortcuts"), "{rows:#?}");
    app.started_by = None;
    app.git.branch = Some("fix".into());
    app.git.main = Some(crate::worktree::Worktree { path: app.cwd.clone(), branch: "main".into() });
    app.git.changed = 3;
    app.git.ahead = 1;
    let rows = screen(&mut app);
    assert!(rows[2].contains("│ fix → main  3 changed ↑1 "), "{rows:#?}");

    app.submit("/code-mode".into(), false);
    std::fs::remove_dir_all(&home).ok();
    assert!(!app.settings.code_mode);
    assert!(text(&app.modes()).is_empty());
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
fn a_permission_digit_inside_the_settle_time_is_ignored_and_esc_denies() {
    let home = std::env::temp_dir().join(format!("agent-tui-permission-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (reply, decision) = mpsc::channel();
    let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "", detail: "ls".into(), grant: "bash:ls".into() };
    app.panel = Some(Panel::Permission { request, reply, index: 0, opened: Instant::now() });
    app.key(KeyEvent::from(KeyCode::Char('1')));
    app.key(KeyEvent::from(KeyCode::Down));
    let Some(Panel::Permission { index, .. }) = &app.panel else { panic!("a digit inside the settle time answered the prompt") };
    assert_eq!(*index, 1);
    app.key(KeyEvent::from(KeyCode::Esc));
    assert!(app.panel.is_none());
    assert!(matches!(decision.try_recv(), Ok(Decision::Deny)));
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
    assert!(rows[4].starts_with("❯ ■ cr-1   in 59"), "{}", rows[4]);
    assert!(rows[4].ends_with("s · check CI"), "{}", rows[4]);
    assert_eq!(rows.last().unwrap(), "↑/↓ to select · Tab to switch · x to cancel · Esc to close");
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
fn ctrl_c_on_context_windows_goes_back_to_its_settings_row() {
    let home = std::env::temp_dir().join(format!("agent-tui-ctrl-c-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.panel = Some(Panel::ContextWindows { tab: 0, query: Editor::new(), index: 0 });
    app.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(matches!(app.panel, Some(Panel::Settings { row: Setting::ContextWindow, .. })));
}

#[test]
fn left_focuses_the_sessions_sidebar_from_the_prompts_start() {
    let home = std::env::temp_dir().join(format!("agent-tui-sessions-screen-{}", std::process::id()));
    let mut app = test_app(&home);
    app.editor.set("ab");
    app.key(KeyEvent::from(KeyCode::Left));
    app.key(KeyEvent::from(KeyCode::Left));
    assert!(app.panel.is_none(), "← walks the cursor through the text first");
    app.key(KeyEvent::from(KeyCode::Left));
    assert!(matches!(app.panel, Some(Panel::Sessions)) && app.editor.text() == "ab", "then focuses the sidebar, the message kept");
    app.panel = None;
    app.editor.set("");
    app.key(KeyEvent::from(KeyCode::Left));
    let shown = app.frame(80, 20).0.iter().map(text).collect::<Vec<_>>().join("\n");
    let beside = app.frame(120, 20).0.iter().map(text).collect::<Vec<_>>();
    std::fs::remove_dir_all(&home).ok();
    assert!(matches!(app.panel, Some(Panel::Sessions)));
    assert!(shown.starts_with("Sessions  today\n") && shown.ends_with("h subs · esc") && !shown.contains("Ask, /command, @file"), "a narrow terminal shows only the sidebar: {shown}");
    assert!(beside.iter().all(|line| line.chars().nth(46) == Some('│')), "{beside:#?}");
    assert!(beside[0].starts_with("Sessions  today") && beside.iter().any(|line| line.contains("Ask, /command, @file")), "the session draws beside the sidebar: {beside:#?}");
    app.key(KeyEvent::from(KeyCode::Esc));
    assert!(app.panel.is_none() && app.sessions.is_some(), "Esc gives the keys back, the sidebar stays");
    for key in [KeyCode::Left, KeyCode::Char('/'), KeyCode::Char('n')] {
        app.key(KeyEvent::from(key));
    }
    assert_eq!(app.sessions.as_ref().and_then(|sidebar| sidebar.search.as_deref()), Some("n"), "n types into the search");
    app.key(KeyEvent::from(KeyCode::Esc));
    assert!(matches!(&app.panel, Some(Panel::Sessions)) && app.sessions.as_ref().is_some_and(|sidebar| sidebar.search.is_none()), "Esc leaves the search, not the screen");
    app.key(KeyEvent::from(KeyCode::Esc));
    let (commands, sent) = mpsc::channel();
    app.commands = commands;
    app.key(KeyEvent::from(KeyCode::Left));
    app.key(KeyEvent::from(KeyCode::Char('n')));
    assert!(app.panel.is_none() && sent.try_iter().any(|command| matches!(command, Command::Clear)), "n starts a new session");
    app.working = None;
    app.key(KeyEvent::from(KeyCode::Char('?')));
    assert!(app.editor.is_empty() && matches!(app.entries.last().map(|entry| &entry.item), Some(Item::Lines(_))), "? on an empty prompt lists the shortcuts");
    app.key(KeyEvent::from(KeyCode::Char('a')));
    app.key(KeyEvent::from(KeyCode::Char('?')));
    assert_eq!(app.editor.text(), "a?");
}

#[test]
fn p_moves_this_session_to_a_project_the_sidebar_lists_also_without_a_session() {
    let home = std::env::temp_dir().join(format!("agent-tui-sessions-new-{}", std::process::id()));
    let mut app = test_app(&home);
    let (elsewhere, api, web) = (home.join("elsewhere"), home.join("code/api"), home.join("code/web"));
    for folder in [&elsewhere, &api, &web] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let info = |id: &str, cwd: &Path| SessionInfo {
        id: id.into(),
        cwd: cwd.display().to_string(),
        name: None,
        title: id.into(),
        turns: 1,
        modified: SystemTime::now(),
        parent: None,
        prompt: String::new(),
        pull_requests: Vec::new(),
    };
    let saved = [info("here", &app.cwd), info("there", &elsewhere), info("in api", &api)];
    let projects = vec![api.display().to_string(), web.display().to_string()];
    let moved_by = |app: &mut App, index: usize, keys: &[KeyCode]| {
        let (commands, sent) = mpsc::channel();
        (app.commands, app.working) = (commands, None);
        app.deferred_commands.clear();
        let rows = sessions_screen::session_rows(&saved, &[], "", &crate::serve::Shown::default(), &[]);
        (app.sessions, app.panel) = (Some(sessions_screen::SessionsSidebar { index, rows, projects: projects.clone(), ..Default::default() }), Some(Panel::Sessions));
        let screen = app.frame(120, 30).0.iter().map(text).collect::<Vec<_>>().join("\n");
        for key in keys {
            app.key(KeyEvent::from(*key));
        }
        let sent: Vec<Command> = sent.try_iter().collect();
        let new = sent.iter().any(|command| matches!(command, Command::Clear));
        // Moving an idle session runs at once; behind /clear it waits its turn.
        let moved = sent.into_iter().chain(app.deferred_commands.drain(..)).find_map(|command| if let Command::Worktree(path) = command { Some(path) } else { None });
        (new, moved, screen)
    };
    let (new, moved, screen) = moved_by(&mut app, 1, &[KeyCode::Char('n')]);
    assert!(new && moved == Some(elsewhere.clone()), "n starts a new session in the selected row's folder");
    let listed = |folder: &str| screen.contains(&format!("~{}{folder}", std::path::MAIN_SEPARATOR));
    assert!(screen.contains("Projects") && listed("code/web") && !listed("code/api\n"), "web has no session, so it is listed: {screen}");
    let (new, moved, _) = moved_by(&mut app, 0, &[KeyCode::Char('p'), KeyCode::Char('w'), KeyCode::Char('e'), KeyCode::Enter]);
    assert!(!new && moved == Some(web.clone()), "p moves this session to the folder typed: {moved:?}");
    let (new, moved, _) = moved_by(&mut app, 1, &[KeyCode::Char('p'), KeyCode::Enter]);
    assert!(!new && moved == Some(elsewhere), "the picker starts on the selected row's folder: {moved:?}");
    let (new, moved, _) = moved_by(&mut app, 3, &[KeyCode::Enter]);
    assert!(!new && moved == Some(web), "Enter on a project row moves this session there");
    let (_, moved, _) = moved_by(&mut app, 0, &[KeyCode::Char('p'), KeyCode::Enter]);
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(moved, None, "the session's own folder needs no move");
}

#[test]
fn a_sidebar_row_is_one_line_with_the_topic_without_the_project() {
    let home = std::env::temp_dir().join(format!("agent-tui-sessions-topic-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let saved = [SessionInfo {
        id: "a".into(),
        cwd: "/repo".into(),
        name: Some("agent｜Fix login".into()),
        title: "the login form drops the cookie".into(),
        turns: 1,
        modified: SystemTime::now(),
        parent: None,
        prompt: "the login form drops the cookie".into(),
        pull_requests: Vec::new(),
    }];
    let rows = sessions_screen::session_rows(&saved, &[], "", &crate::serve::Shown::default(), &[]);
    (app.sessions, app.panel) = (Some(sessions_screen::SessionsSidebar { rows, ..Default::default() }), Some(Panel::Sessions));
    let screen = app.frame(120, 20).0.iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen.contains("Fix login") && !screen.contains("agent｜"), "{screen}");
    assert!(!screen.contains("drops the cookie"), "no line under the title: {screen}");
}

#[test]
fn a_session_shows_its_newest_pull_request_colored_by_its_state() {
    let home = std::env::temp_dir().join(format!("agent-tui-sessions-pr-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let url = |number: u32| format!("https://github.com/o/r/pull/{number}");
    let info = |id: &str, parent: Option<&str>, pull_requests: Vec<String>| SessionInfo {
        id: id.into(),
        cwd: "/repo".into(),
        name: None,
        title: format!("{id} title"),
        turns: 1,
        modified: SystemTime::now(),
        parent: parent.map(String::from),
        prompt: String::new(),
        pull_requests,
    };
    let saved = [info("fix", None, vec![url(129), url(130)]), info("sub", Some("fix"), Vec::new())];
    app.session_prs.insert(url(130), "MERGED".into());
    (app.sessions, app.panel) =
        (Some(sessions_screen::SessionsSidebar { index: 0, rows: sessions_screen::session_rows(&saved, &[], "", &crate::serve::Shown::default(), &[]), ..Default::default() }), Some(Panel::Sessions));
    let shown: Vec<String> = app.frame(120, 20).0.iter().map(text).collect();
    let row = |title: &str| shown.iter().find(|line| line.contains(title)).cloned().expect("the row shows");
    assert!(row("fix title").contains("#130+1 now"), "{shown:#?}");
    assert!(!row("sub title").contains('#'), "a subagent links its own: {shown:#?}");
    let pill = app.frame(120, 20).0.into_iter().flatten().find(|part| part.text == "#130").expect("the PR span");
    assert_eq!(pill.style.fg, sessions_screen::BACKGROUND.fg, "merged draws in purple");
}

#[test]
fn h_hides_subagents_and_started_sessions_and_keeps_the_cursor_in_their_tree() {
    let home = std::env::temp_dir().join(format!("agent-tui-sessions-nested-{}", std::process::id()));
    let mut app = test_app(&home);
    let info = |id: &str, parent: Option<&str>| SessionInfo {
        id: id.into(),
        cwd: "/repo".into(),
        name: None,
        title: format!("{id} title"),
        turns: 1,
        modified: SystemTime::now(),
        parent: parent.map(String::from),
        prompt: String::new(),
        pull_requests: Vec::new(),
    };
    let saved = [info("fix", None), info("sub", Some("fix")), info("other", None)];
    (app.sessions, app.panel) =
        (Some(sessions_screen::SessionsSidebar { index: 1, rows: sessions_screen::session_rows(&saved, &[], "", &crate::serve::Shown::default(), &[]), ..Default::default() }), Some(Panel::Sessions));
    let state = |app: &mut App| {
        let screen = app.frame(120, 20).0.iter().map(text).collect::<Vec<_>>().join("\n");
        let sessions_screen::SessionsSidebar { index, rows, .. } = app.sessions.as_ref().expect("the sidebar is open");
        let shown = sessions_screen::visible(rows, 0, None, app.settings.hide_nested_sessions);
        (shown.iter().map(|row| row.id.clone()).collect::<Vec<_>>(), shown[*index].id.clone(), screen.contains("subagents hidden"))
    };
    app.key(KeyEvent::from(KeyCode::Char('h')));
    let hidden = state(&mut app);
    let saved_setting = crate::settings::load(&home).unwrap().hide_nested_sessions;
    app.key(KeyEvent::from(KeyCode::Char('h')));
    let shown = state(&mut app);
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(hidden, (vec!["fix".to_string(), "other".to_string()], "fix".to_string(), true), "the cursor moves from the subagent to its session");
    assert!(saved_setting, "the choice outlives the session");
    assert_eq!(shown, (vec!["fix".to_string(), "sub".to_string(), "other".to_string()], "fix".to_string(), false));
}

#[test]
fn the_sidebar_stays_beside_the_session_picked_and_shows_for_every_terminal() {
    let home = std::env::temp_dir().join(format!("agent-tui-sessions-kept-{}", std::process::id()));
    let mut app = test_app(&home);
    let info = |id: &str| SessionInfo {
        id: id.into(),
        cwd: "/repo".into(),
        name: None,
        title: format!("{id} title"),
        turns: 1,
        modified: SystemTime::now(),
        parent: None,
        prompt: String::new(),
        pull_requests: Vec::new(),
    };
    let saved = [info("here"), info("there")];
    let peer = Peer { pid: 7, session: "there".into(), title: String::new(), cwd: String::new(), busy: false, started_by: String::new(), first_session: String::new(), socket: PathBuf::new() };
    let rows = sessions_screen::session_rows(&saved, &[(peer, crate::serve::Shown::default())], "here", &crate::serve::Shown::default(), &[]);
    (app.sessions, app.panel) = (Some(sessions_screen::SessionsSidebar { index: 0, rows, ..Default::default() }), Some(Panel::Sessions));
    let (client, lines) = server::Client::fake(1);
    app.clients.push(client);
    app.typing_client = Some(1);
    app.key(KeyEvent::from(KeyCode::Enter));
    app.key(KeyEvent::from(KeyCode::Char('x')));
    let (screen, cursor) = app.frame(120, 20);
    let screen: Vec<String> = screen.iter().map(text).collect();
    assert!(app.panel.is_none() && app.sessions.is_some(), "Enter gives the keys back to the session and keeps the sidebar");
    assert_eq!(app.editor.text(), "x");
    assert!(screen.iter().all(|line| line.chars().nth(46) == Some('│')) && screen[0].starts_with("Sessions"), "{screen:#?}");
    assert!(cursor.0 > 46, "the editor's cursor sits right of the sidebar: {cursor:?}");
    app.panel = Some(Panel::Sessions);
    app.key(KeyEvent::from(KeyCode::Down));
    app.key(KeyEvent::from(KeyCode::Enter));
    let attach = json!({"attach": 7}).to_string();
    assert!(lines.try_iter().any(|line| line == attach));
    app.panel = Some(Panel::Sessions);
    app.key(KeyEvent::from(KeyCode::Esc));
    assert!(app.panel.is_none() && app.sessions.is_some(), "Esc gives the keys back and the sidebar stays");
    app.settings.sessions_sidebar = false;
    assert!(!text(&app.frame(120, 20).0[0]).starts_with("Sessions"), "sessions_sidebar off hides it while the session has the keys");
    app.panel = Some(Panel::Sessions);
    assert!(text(&app.frame(120, 20).0[0]).starts_with("Sessions"), "and shows it while it has them");
    app.panel = None;
    app.sessions = None;
    app.add_client(server::Client::fake(2).0);
    std::fs::remove_dir_all(&home).ok();
    assert!(app.sessions.is_some(), "a terminal arriving shows it");
}

#[test]
fn a_shown_sidebar_reads_live_states_and_its_cursor_follows_this_session_until_it_has_the_keys() {
    let home = std::env::temp_dir().join(format!("agent-tui-sessions-read-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let info = |id: &str| SessionInfo {
        id: id.into(),
        cwd: "/repo".into(),
        name: None,
        title: id.into(),
        turns: 1,
        modified: SystemTime::now(),
        parent: None,
        prompt: String::new(),
        pull_requests: Vec::new(),
    };
    let peer = Peer { pid: 7, session: "busy".into(), title: String::new(), cwd: String::new(), busy: true, started_by: String::new(), first_session: String::new(), socket: PathBuf::new() };
    let live = [(peer, crate::serve::Shown::default())];
    app.session_id = "here".into();
    app.sessions = Some(sessions_screen::SessionsSidebar { index: 0, rows: Vec::new(), ..Default::default() });
    app.sessions_read(&[info("busy"), info("here")], &live);
    let unfocused = app.sessions.as_ref().map(|sidebar| (sidebar.index, sidebar.rows[0].activity == sessions_screen::Activity::Working));
    app.panel = Some(Panel::Sessions);
    app.sessions.as_mut().unwrap().index = 0;
    app.sessions_read(&[info("new"), info("busy"), info("here")], &live);
    let focused = app.sessions.as_ref().map(|sidebar| sidebar.index);
    assert_eq!(unfocused, Some((1, true)), "on this session's row, the other one shown working");
    assert_eq!(focused, Some(1), "the cursor stays on busy while a new row comes above it");
}

#[test]
fn settings_hide_the_editor_and_the_footer() {
    let home = std::env::temp_dir().join(format!("agent-tui-settings-alone-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let screen = |app: &mut App| app.frame(80, 40).0.iter().map(text).collect::<Vec<_>>().join("\n");
    assert!(screen(&mut app).contains("Ask, /command, @file"));
    app.panel = Some(Panel::Settings { row: Setting::Model, query: Editor::new() });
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
fn usage_tab_cycles_its_tabs_and_other_keys_do_nothing() {
    let home = std::env::temp_dir().join(format!("agent-tui-usage-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.panel = Some(Panel::Usage { tab: USAGE_TABS.len() - 1, totals: Default::default(), days: Default::default() });
    app.key(KeyEvent::from(KeyCode::Tab));
    app.key(KeyEvent::from(KeyCode::Char('x')));
    assert!(matches!(app.panel, Some(Panel::Usage { tab: 0, .. })));
}

#[test]
fn alt_up_keeps_the_draft_and_a_gap_in_the_images_does_not_panic() {
    let home = std::env::temp_dir().join(format!("agent-tui-draft-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AA"}, DROPPED_PATH: "/a.png"});

    app.steering.lock().unwrap().push(("queued one".into(), Vec::new()));
    app.editor.set("draft");
    app.key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT));
    assert_eq!(app.editor.text(), "draft\n\nqueued one");

    app.settings.mid_turn = "steer".into();
    app.working = Some(Instant::now());
    app.images = vec![Value::Null, image.clone()];
    app.submit("see [Image #2]".into(), false);
    let steering = std::mem::take(&mut *app.steering.lock().unwrap());
    assert_eq!(steering.len(), 1);
    assert_eq!(steering[0].1, [Value::Null, json!({"type": "image", "source": image["source"]})]);

    app.images = vec![Value::Null, image.clone()];
    assert_eq!(app.take_images("[Image #1] typed by hand, [Image #2]").len(), 1);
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
    assert_eq!(peer_notice(text), Some(("peer 122d9a8d · vscode-gpui/m11-layout".into(), "Layout done.\nTests pass.\nMerging.".into())));
    assert_eq!(peer_notice("Session laptop:def456 (/src/app) went idle."), Some(("peer laptop:def456 · app".into(), "went idle".into())));
    assert_eq!(peer_notice("Ran `ls`"), None);
}

#[test]
fn error_notices_get_the_error_tone() {
    assert!(matches!(notice_tone(r#"API stream error: {"type":"overloaded_error"}. Retrying in 2s."#), Tone::Error));
    assert!(matches!(notice_tone("headroom sync failed: x"), Tone::Error));
    assert!(matches!(notice_tone("Compacting context..."), Tone::Info));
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
    let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
    let agent = Agent::new(client, &settings, home.clone(), cwd.clone(), session, home.join("sessions"), None);
    let setup = Setup { home: home.clone(), settings, prompt: None, pick_session: false, modes_error: None, plugin_updates: Vec::new(), missing_cwd: None, placed: None };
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
    app.steering.lock().unwrap().push(("then this".into(), Vec::new()));

    app.key(KeyEvent::from(KeyCode::Esc));

    assert!(app.abort.load(Ordering::Relaxed));
    assert!(!app.retract, "the prompt the steering builds on would go back to the editor");
}

#[test]
fn reload_restarts_the_same_session_with_its_model_effort_mode_trust_and_starter() {
    let home = std::env::temp_dir().join(format!("agent-tui-reload-{}", std::process::id()));
    let cwd = Path::new("/repo");
    let mut settings = crate::settings::load(&home).unwrap();
    (settings.model, settings.thinking, settings.permission_mode) = ("claude-opus-5-5".into(), "high".into(), Mode::FullAccess);
    settings.trusted_projects.push(crate::agent::prompt::trust_root(cwd).display().to_string());

    let options = crate::parse_args(worker::reload_args("abc123", &settings, cwd, Some("studio:def456"), "Reloaded v1.2.3")).unwrap();

    assert!(options.serve && options.trust);
    assert!(matches!(&options.resume, Some(crate::Resume::Id(id)) if id == "abc123"));
    assert_eq!((options.model.as_deref(), options.thinking.as_deref(), options.permission_mode), (Some("claude-opus-5-5"), Some("high"), Some(Mode::FullAccess)));
    assert_eq!((options.started_by.as_deref(), options.placed.as_deref()), (Some("studio:def456"), Some("Reloaded v1.2.3")));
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
    assert!(matches!(app.deferred_commands.front(), Some(Command::Reload(_))));
}

#[test]
fn reload_keeps_the_server_while_a_message_typed_during_the_update_waits() {
    let home = std::env::temp_dir().join(format!("agent-tui-reload-waiting-{}", std::process::id()));
    let mut app = test_app(&home);
    app.steering.lock().unwrap().push(("typed during the download".into(), Vec::new()));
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
    let checkout = |branch: &str, files: Vec<git_sidebar::Changed>| git_sidebar::Checkout { repo: "app".into(), branch: branch.into(), path: home.clone(), linked: branch != "main", files };
    app.git_sidebar_read(vec![checkout("main", vec![file.clone()]), checkout("feat", Vec::new())]);
    let lines: Vec<String> = app.git_sidebar_view(6).iter().map(text).collect();
    assert!(lines[1].contains("app main") && lines[1].trim_end().ends_with('1'), "{lines:?}");
    assert!(lines[2].contains("M src/main.rs") && lines[2].contains("+4 -1"), "{lines:?}");
    assert!(lines[3].contains("app feat") && lines[3].contains("clean"), "{lines:?}");

    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    let change = |diff: &str| FileChange { path: "src/main.rs".into(), diff: diff.into() };
    app.git_diff_drawn(home.clone(), change("@@ -1 +1 @@\n-a\n+b\n"), Vec::new());
    assert!(matches!(&app.panel, Some(Panel::Diff { files, .. }) if files[0].path == "src/main.rs"));
    if let Some(Panel::Diff { scroll, .. }) = app.panel.as_mut() {
        *scroll = 1;
    }
    app.git_diff_drawn(home.clone(), change("@@ -1 +1 @@\n-a\n+c\n"), Vec::new());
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
