use super::*;

fn with_app(test: &str, run: impl FnOnce(&mut App)) {
    let home = std::env::temp_dir().join(format!("agent-window-{test}-{}", std::process::id()));
    let mut app = test_app(&home);
    run(&mut app);
    std::fs::remove_dir_all(&home).unwrap();
}

fn load_models(app: &mut App) {
    let cache = app.home.join(".agents/cache");
    let models = ["a", "b", "unavailable"].map(|name| Model {
        id: format!("openai-codex/{name}"),
        name: format!("Model {name}"),
        provider: "openai-codex".into(),
        accounts: if name == "unavailable" { vec![] } else { vec!["work".into()] },
        efforts: vec!["low".into(), "high".into()],
        ..Model::default()
    });
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("models.json"), crate::api::models::to_cache(&models)).unwrap();
    app.settings.model = models[0].id.clone();
    assert!(app.client.load_cached_catalog(&app.settings.model));
    app.catalog_ready = true;
}

#[test]
fn terminal_corner_obeys_the_cost_and_account_preferences_independently() {
    with_app("corner-preferences", |app| {
        load_models(app);
        app.session_usage = vec![crate::agent::usage::ModelTotal { model: app.settings.model.clone(), requests: vec![crate::agent::usage::Request { billed: Some(1.25), ..Default::default() }] }];
        let corner = |app: &App| app.corner().iter().map(text).collect::<Vec<_>>();
        let has_cost = |app: &App| corner(app).iter().any(|line| line.contains("$1.250"));
        let has_account = |app: &App| corner(app).iter().any(|line| line == "work");
        assert!(has_cost(app) && has_account(app));
        app.settings.footer_account = false;
        assert!(has_cost(app) && !has_account(app));
        app.settings.footer_cost = false;
        app.settings.footer_account = true;
        assert!(!has_cost(app) && has_account(app));
    });
}

#[test]
fn terminal_slash_menu_scrolls_at_the_selected_row_limit_and_counts_remaining_commands() {
    with_app("menu-preferences", |app| {
        app.editor.set("/");
        let count = app.menu_matches().len();
        assert!(count > 6);
        assert_eq!(app.settings.menu_rows, 6);
        let menu = |app: &App| app.menu(120).iter().map(text).collect::<Vec<_>>();
        assert_eq!(menu(app).len(), 8);
        app.settings.menu_rows = 4;
        let first = menu(app);
        assert_eq!(first.len(), 6);
        assert!(first.last().unwrap().contains(&format!("↓ {} more", count - 4)));
        app.menu_index = 4;
        let next = menu(app);
        assert_eq!(next[1], first[2]);
        assert!(next.last().unwrap().contains(&format!("↓ {} more", count - 5)));
        app.menu_index = count - 1;
        assert!(menu(app).last().unwrap().contains(&format!("{count}/{count}")));
    });
}

fn watch(app: &mut App, client: u64) -> Receiver<String> {
    let (mut watcher, lines) = server::Watcher::fake(client);
    watcher.controls = true;
    app.handle(Msg::Watching(watcher, None));
    lines.try_iter().for_each(drop);
    lines
}

#[test]
fn attached_terminals_share_the_smallest_frame_but_requests_follow_the_typist() {
    with_app("terminals", |app| {
        let (first, a) = server::Client::fake(1);
        let (second, b) = server::Client::fake(2);
        app.add_client(first);
        app.add_client(second);
        app.input(1, Input::Resize(120, 22));
        app.input(2, Input::Resize(86, 40));
        app.input(1, Input::Paste("fixture".into()));
        app.draw();
        assert_eq!((app.size.0 + app.git_sidebar_shown, app.size.1), (86, 22));
        let frame = receive(&a);
        assert_eq!(frame, receive(&b));
        assert!(frame.last().unwrap()["output"].as_str().unwrap().contains("fixture"));
        let copy = json!({"copy":"local"});
        app.ask_terminal(copy.clone());
        assert_eq!(receive(&a), [copy]);
        assert!(receive(&b).is_empty());
        app.input(2, Input::FocusGained);
        app.detach();
        assert!(receive(&b).last().unwrap()["exit"].as_str().unwrap().contains("Detached"));
        app.draw();
        assert_eq!((app.size.0 + app.git_sidebar_shown, app.size.1), (120, 22));
        assert!(receive(&a).last().unwrap()["output"].is_string());
        let (third, c) = server::Client::fake(3);
        app.add_client(third);
        app.moved("test".into(), Ok(()));
        let moved = receive(&a);
        assert_eq!(moved.last(), receive(&c).last());
        assert_eq!(moved.last().unwrap()["goto"], json!({"session":app.session_id,"environment":"test","cwd":app.cwd,"resume":true}));
        assert!(app.quit && app.clients.is_empty());
    });
}

#[test]
fn git_is_read_rarely_only_while_every_terminal_reports_lost_focus() {
    with_app("git-focus", |app| {
        app.git_sidebar.open = true;
        let started = Instant::now();
        app.handle(Msg::Git(app.cwd.clone(), Git::default(), Duration::ZERO));
        app.handle(Msg::GitSidebar(app.cwd.clone(), Vec::new(), Duration::ZERO));
        let read = Instant::now();
        let starts = |app: &App, now: Instant| {
            let footer = app.git_read_starts(now, app.git_due, app.git_seen_due);
            assert_eq!(footer, app.git_read_starts(now, app.git_sidebar.due, app.git_sidebar.seen_due));
            footer
        };
        let often = |app: &App| starts(app, read + GIT_REFRESH);
        assert!(!starts(app, read + GIT_REFRESH_UNSEEN), "nobody attached");
        app.add_client(server::Client::fake(1).0);
        assert!(often(app), "a terminal that never reported focus");
        app.input(1, Input::FocusLost);
        assert!(!often(app));
        assert!(starts(app, read + GIT_REFRESH_UNSEEN));
        app.input(1, Input::FocusGained);
        assert!(often(app));
        assert!(!starts(app, started + GIT_REFRESH - Duration::from_millis(1)), "switching windows quickly starts no extra reads");
        app.input(1, Input::FocusLost);
        app.add_client(server::Client::fake(2).0);
        assert!(often(app), "a new terminal");
        app.input(2, Input::FocusLost);
        assert!(!often(app));
        app.input(2, Input::FocusGained);
        assert!(often(app), "one of two has focus");
        app.handle(Msg::Detached(2));
        assert!(!often(app), "the focused terminal dropped");
        app.handle(Msg::Done(Ok("done".into())));
        assert!(app.git_read_starts(Instant::now(), app.git_due, app.git_seen_due), "the session's own turn ended");
    });
}

#[test]
#[cfg(unix)]
fn a_branch_the_turn_switched_to_reaches_the_status_line_command() {
    with_app("status-line-branch", |app| {
        let (events, inbox) = mpsc::channel();
        app.events = events;
        app.settings.status_line_command = "grep -o '\"git_branch\":\"[a-z]*\"'".into();
        app.turn_ended = Some(Instant::now());
        app.handle(Msg::Git(app.cwd.clone(), Git { branch: Some("feature".into()), ..Git::default() }, Duration::ZERO));
        let Ok(Msg::StatusLine(lines)) = inbox.recv_timeout(Duration::from_secs(10)) else { panic!("the command did not run again") };
        assert_eq!(lines, [r#""git_branch":"feature""#]);
    });
}

#[test]
fn environment_and_attach_release_only_the_terminal_asking_to_switch() {
    with_app("switch", |app| {
        let (mut client, first) = server::Client::fake(1);
        client.place.environments = vec!["local".into(), "studio".into()];
        let (second, other) = server::Client::fake(2);
        app.add_client(client);
        app.add_client(second);
        app.input(1, Input::FocusGained);
        app.switch_environment("missing");
        assert!(receive(&first).is_empty() && app.clients.len() == 2);
        app.switch_environment("studio");
        assert_eq!(receive(&first).last(), Some(&json!({"switch":"studio","private":true})));
        assert!(receive(&other).is_empty() && app.clients.len() == 1 && !app.quit);
        let (selected, third) = server::Client::fake(3);
        app.add_client(selected);
        app.input(3, Input::FocusGained);
        app.panel = Some(Panel::Running {
            index: 0,
            sessions: vec![crate::agent::peers::Peer {
                pid: 42,
                private: false,
                session: "test".into(),
                title: String::new(),
                cwd: "/demo".into(),
                busy: false,
                started_by: String::new(),
                first_session: "test".into(),
                socket: PathBuf::new(),
            }],
            confirm: false,
        });
        app.running_key(KeyCode::Enter);
        assert_eq!(receive(&third).last(), Some(&json!({"attach":42})));
        assert!(receive(&other).is_empty() && app.clients.len() == 1 && !app.quit);
    });
}

#[test]
fn repeated_ids_never_start_another_action_and_private_errors_do_not_broadcast() {
    with_app("duplicate", |app| {
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let request = json!({"control":{"id":7,"method":"command","text":"/workspace"}});
        for bad in [json!({"id":7,"method":"future"}), json!({"id":7,"method":"queue","text":"idle"})] {
            send(app, json!({"control":bad}));
            assert!(receive(&lines)[0]["control"]["error"].is_string());
        }
        send(app, request.clone());
        assert!(matches!(sent.try_recv(), Ok(Command::Window(..))));
        send(app, request);
        assert_eq!(receive(&lines)[0]["control"], json!({"id":7,"error":"That request id is already in use."}));
        assert!(sent.try_recv().is_err() && receive(&other).is_empty());
    });
}

#[test]
fn window_help_and_shortcuts_share_terminal_entries_even_while_a_turn_runs() {
    with_app("help", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let command = |app: &mut App, text: &str| {
            let control = reply(app, &inbox, &lines, json!({"method":"command","id":9,"text":text}));
            control["result"]["text"].as_str().unwrap().to_string()
        };
        let help = command(app, "/help");
        let mut rows = help.lines();
        // The three rows after the built-in commands: skills, prompts and profiles.
        assert_eq!(rows.next(), Some(format!("{} commands", BUILTIN_COMMANDS.len() + 3).as_str()));
        for &(name, _, description) in BUILTIN_COMMANDS {
            assert_eq!(rows.next().unwrap(), format!("/{name:<14}\t{description}"));
        }
        assert_eq!(rows.collect::<Vec<_>>(), ["/skill:<name>  \trun a skill (0 loaded)", "/prompt:<name> \trun a prompt (0 loaded)", "/profile:<name>\tturn a skill profile on or off (0 defined)",]);
        let start = Instant::now();
        app.working = Some(start);
        app.editor.set("unfinished terminal text");
        let entries = app.entries.len();
        assert_eq!(command(app, "/help"), help);
        let shortcuts = command(app, "/hotkeys");
        let mut rows = shortcuts.lines();
        assert_eq!(rows.next(), Some("ℹ hotkeys"));
        for (group, keys) in HOTKEYS {
            assert_eq!(rows.next().unwrap().trim(), group);
            for &(key, action) in keys {
                let row = rows.next().unwrap().trim();
                assert_eq!(row.strip_prefix(key).unwrap().trim(), action);
            }
        }
        assert!(rows.next().is_none());
        assert_eq!(app.working, Some(start));
        assert_eq!(app.editor.text(), "unfinished terminal text");
        assert_eq!(app.entries.len(), entries);
        assert!(receive(&other).is_empty());

        app.working = None;
        app.settings.skill_profiles.insert("safe".into(), Vec::new());
        let meta = workflow::Meta { name: "test-workflow".into(), description: "Run the fixture".into(), phases: Vec::new() };
        app.saved_workflows.push(workflow::Saved { meta, path: Some(app.home.join("test-workflow.js")), script: String::new() });
        let expanded = command(app, "/help");
        assert!(expanded.starts_with(&format!("{} commands\n", BUILTIN_COMMANDS.len() + 4)));
        assert!(expanded.contains("/test-workflow \tRun the fixture"));
        assert!(expanded.ends_with("/profile:<name>\tturn a skill profile on or off (1 defined)"));
        assert!(app.working.is_none());
    });
}

#[test]
fn a_workflow_name_cannot_route_a_window_action_to_the_terminal_parser() {
    with_app("reserved", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        for name in ["quit", "exit", "detach", "resume"] {
            let meta = workflow::Meta { name: name.into(), description: "Reserved name".into(), phases: Vec::new() };
            app.saved_workflows.push(workflow::Saved { meta, path: None, script: String::new() });
            let result = reply(app, &inbox, &lines, json!({"method":"command","id":7,"text":format!("/{name}")}));
            assert!(result["error"].is_string() && !app.quit && app.panel.is_none() && app.working.is_none(), "/{name}");
        }
    });
}

#[test]
fn a_managed_window_cannot_use_another_clients_higher_permissions() {
    with_app("policy", |app| {
        let inbox = start_worker(app, vec![]);
        let (mut watcher, lines) = server::Watcher::fake(1);
        watcher.controls = true;
        watcher.limit = controls::Limit::parse("ask");
        app.handle(Msg::Watching(watcher, None));
        let snapshot = receive(&lines);
        let options = snapshot.last().unwrap()["update"]["configOptions"].as_array().unwrap();
        let modes = options.iter().find(|row| row["id"] == "mode").unwrap()["options"].as_array().unwrap();
        assert_eq!(modes.iter().map(|row| row["value"].as_str().unwrap()).collect::<Vec<_>>(), ["ask", "plan"]);
        app.apply_settings(|s| s.permission_mode = Mode::FullAccess);
        app.handle(inbox.recv_timeout(Duration::from_secs(3)).unwrap());
        let _ = receive(&lines);
        for control in [
            json!({"method":"set_option","id":2,"option":"mode","value":"auto"}),
            json!({"method":"set_option","id":2,"option":"model","value":"openai-codex/b"}),
            json!({"method":"command","id":2,"text":"/permissions full-access"}),
            json!({"method":"command","id":2,"text":"/plan exit"}),
            json!({"method":"command","id":2,"text":"/code-review"}),
            json!({"method":"steer","id":2,"text":"unsafe"}),
            json!({"method":"queue","id":2,"text":"unsafe"}),
        ] {
            let refused = reply(app, &inbox, &lines, control);
            assert!(refused["error"].as_str().unwrap().contains("managed limit"), "{refused}");
        }
        send(app, json!({"prompt":[{"type":"text","text":"unsafe"}],"id":3}));
        assert!(receive(&lines)[0]["control"]["error"].as_str().unwrap().contains("managed limit"));
        let lowered = reply(app, &inbox, &lines, json!({"method":"set_option","id":4,"option":"mode","value":"ask"}));
        assert!(lowered["result"]["text"].is_string());
        assert_eq!(*app.permission_mode.lock().unwrap(), Mode::Ask);
        let (commands, _sent) = mpsc::channel();
        app.commands = commands;
        send(app, json!({"prompt":[{"type":"text","text":"restricted"}],"id":5}));
        assert_eq!(receive(&lines).last().unwrap()["turn"], "start");
        app.apply_settings(|s| s.permission_mode = Mode::FullAccess);
        assert_eq!(*app.permission_mode.lock().unwrap(), Mode::Ask);
        app.handle(Msg::Done(Ok("done".into())));
        app.apply_settings(|s| s.permission_mode = Mode::FullAccess);
        assert_eq!(*app.permission_mode.lock().unwrap(), Mode::FullAccess);
    });
}

#[test]
fn plan_cannot_drop_to_a_higher_mode_for_a_handoff_or_a_queued_message() {
    with_app("plan-policy", |app| {
        load_models(app);
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        app.settings.permission_mode = Mode::FullAccess;
        *app.permission_mode.lock().unwrap() = Mode::FullAccess;
        *app.plan.lock().unwrap() = Plan::Drafting;
        let (mut watcher, lines) = server::Watcher::fake(1);
        watcher.controls = true;
        watcher.limit = controls::Limit::parse("plan");
        app.handle(Msg::Watching(watcher, None));
        let _ = receive(&lines);
        *app.plan.lock().unwrap() = Plan::Ready("Inspect the orchard.".into());
        for command in ["/plan implement-here", "/plan implement", "/plan exit"] {
            send(app, json!({"control":{"method":"command","id":11,"text":command}}));
            assert!(receive(&lines).last().unwrap()["control"]["error"].as_str().unwrap().contains("managed limit"));
            assert!(sent.try_recv().is_err());
            assert!(matches!(*app.plan.lock().unwrap(), Plan::Ready(_)));
        }
        *app.plan.lock().unwrap() = Plan::Drafting;
        send(app, json!({"control":{"method":"command","id":1,"text":"/handoff"}}));
        assert!(receive(&lines).last().unwrap()["control"]["error"].as_str().unwrap().contains("managed limit"));
        assert!(sent.try_recv().is_err());
        send(app, json!({"prompt":[{"type":"text","text":"read only"}],"id":2}));
        assert!(matches!(sent.try_recv(), Ok(Command::Prompt(..))));
        app.submit("/plan exit".into(), false);
        assert!(*app.plan.lock().unwrap() == Plan::Drafting && app.queued_commands.is_empty(), "the limit holds mid-turn too");
        app.queued_commands.push_back(("/plan exit".into(), Vec::new(), None));
        send(app, json!({"control":{"method":"queue","id":3,"text":"still read only"}}));
        assert!(receive(&lines).last().unwrap()["control"]["result"].is_object());
        app.handle(Msg::Done(Ok("done".into())));
        let (command, _, _) = app.queued_commands.pop_front().unwrap();
        app.submit(command, false);
        assert_eq!(*app.plan.lock().unwrap(), Plan::Drafting);
        app.start(Command::Clear);
        assert!(sent.try_recv().is_err());
        assert!(app.working.is_none());
    });
}

#[test]
fn commands_return_actionable_panels_without_opening_a_terminal_or_exposing_secrets() {
    with_app("commands", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let other = watch(app, 2);
        app.editor.insert("typing");
        let run = |app: &mut App, text: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":text}));
        let models = run(app, "/model");
        let choose = models["result"]["choices"].as_array().expect("model choices").iter().find(|row| row["label"].as_str().unwrap().contains("Model b")).unwrap();
        assert!(run(app, choose["command"].as_str().unwrap())["result"]["text"].is_string());
        assert_eq!(app.settings.model, "openai-codex/b");
        let _ = receive(&other);
        for name in [
            "help",
            "hotkeys",
            "session",
            "permissions",
            "effort",
            "context",
            "workspace",
            "changes",
            "git",
            "settings",
            "skills",
            "mcp",
            "plugins",
            "usage",
            "history",
            "todos",
            "tasks",
            "workflows",
            "memory",
            "account",
            "status",
            "hooks",
            "sandbox",
            "agents",
        ] {
            let result = run(app, &format!("/{name}"));
            assert!(result["result"]["text"].as_str().is_some_and(|text| !text.is_empty()), "/{name} returned {result}");
            assert!(!result.to_string().contains("acc3ss"), "raw credentials in /{name}");
            assert!(app.panel.is_none() && app.working.is_none(), "/{name} took over the terminal");
        }
        for bad in ["!echo", "/not-a-command secret", "/usagefleet secret", "/login secret", "/quit", "/detach"] {
            let result = run(app, bad);
            assert!(result["error"].is_string() && !result.to_string().contains("secret"), "{bad} returned {result}");
        }
        assert!(!app.quit);
        assert_eq!(app.editor.text(), "typing");
        assert!(receive(&other).is_empty());
    });
}

#[test]
fn memory_access_rechecks_permissions_and_the_plan_before_saving() {
    with_app("doc-permissions", |app| {
        let inbox = start_worker(app, vec![]);
        let (mut viewer, lines) = server::Watcher::fake(1);
        viewer.controls = true;
        viewer.documents = true;
        app.handle(Msg::Watching(viewer, None));
        app.settings.trusted_projects.push(crate::agent::prompt::trust_root(&app.cwd).display().to_string());
        let file = app.cwd.join("AGENTS.md");
        std::fs::write(&file, "project instructions").unwrap();
        let open = |app: &mut App| {
            let list = reply(app, &inbox, &lines, json!({"method":"command","id":9,"text":"/memory"}));
            let row = list["result"]["choices"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["label"].as_str().unwrap().ends_with("AGENTS.md") && row["label"].as_str().unwrap().starts_with("Project"))
                .unwrap();
            reply(app, &inbox, &lines, json!({"method":"command","id":10,"text":row["command"]}))
        };
        let save = |app: &mut App, ticket: &Value| reply(app, &inbox, &lines, json!({"method":"save_memory","id":11,"ticket":ticket,"text":"edited"}));
        let original = open(app)["result"]["document"]["ticket"].clone();
        assert!(original.is_u64());
        *app.plan.lock().unwrap() = Plan::Drafting;
        assert!(save(app, &original)["error"].is_string());
        *app.plan.lock().unwrap() = Plan::Off;
        assert!(save(app, &original)["error"].is_string());
        *app.plan.lock().unwrap() = Plan::Drafting;
        assert!(open(app)["result"].get("document").is_none());
        *app.plan.lock().unwrap() = Plan::Off;
        let original = open(app)["result"]["document"]["ticket"].clone();
        for rule in ["Edit(AGENTS.md)", "Write(AGENTS.md)"] {
            app.settings.permissions.deny = vec![rule.into()];
            assert!(save(app, &original)["error"].is_string());
            let preview = open(app);
            assert!(preview["result"].get("document").is_none() && preview["result"]["text"].as_str().unwrap().contains("project instructions"));
        }
        app.settings.permissions.deny = vec!["Read(AGENTS.md)".into()];
        let denied = open(app);
        assert!(denied["error"].is_string() && !denied.to_string().contains("project instructions"));
        app.settings.permissions.deny.clear();
        let original = open(app)["result"]["document"]["ticket"].clone();
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        let writable = permissions.clone();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).unwrap();
        assert!(save(app, &original)["error"].is_string());
        assert!(open(app)["result"].get("document").is_none());
        std::fs::set_permissions(&file, writable).unwrap();
        assert_eq!(std::fs::read_to_string(file).unwrap(), "project instructions");
    });
}

#[test]
fn a_manual_todo_edit_is_saved_before_broadcast_and_kept_out_of_private_sessions() {
    with_app("todos", |app| {
        app.todos.lock().unwrap().apply(&json!({"action":"create","subject":"Check it"})).unwrap();
        app.panel = Some(Panel::Todos { index: 0 });
        let lines = watch(app, 1);
        app.todos_key(KeyCode::Char(' '));
        assert_eq!(receive(&lines)[0]["update"]["entries"][0]["status"], "in_progress");
        assert!(!app.sessions_dir.exists());
        let session = Session::start(&app.sessions_dir, true, &app.cwd, "m").unwrap();
        let path = session.path.clone().unwrap();
        app.session_path = session.display_path();
        app.session_id = session.id.clone();
        app.todos_key(KeyCode::Char(' '));
        assert_eq!(receive(&lines)[0]["update"]["entries"][0]["status"], "completed");
        let saved = Session::history(&path).unwrap().todos;
        assert_eq!(saved, *app.todos.lock().unwrap());
        drop(session);
        std::fs::remove_file(path).unwrap();
        send(app, json!({"control":{"method":"command","id":9,"text":"/todos delete 1"}}));
        let failed = receive(&lines);
        assert_eq!(failed.len(), 1);
        assert!(failed[0]["control"]["error"].is_string());
        assert_eq!(saved, *app.todos.lock().unwrap());
    });
}

#[cfg(unix)]
#[test]
fn stopping_a_shell_waits_for_its_final_status_and_offers_no_stale_stop_button() {
    with_app("task-stop", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let input = json!({"command":"sleep 5","description":"Local report"});
        let before = crate::process::now_ms();
        app.terminals.lock().unwrap().start(&input, &app.cwd, None, &app.follow_ups).unwrap();
        let running = reply(app, &inbox, &lines, json!({"id":7,"method":"command","text":"/tasks"}));
        let started = running["result"]["tasks"][0]["started"].as_u64().expect("when the shell began");
        // One millisecond off either way: a clock's reading and the time since it are rounded apart.
        assert!((before.saturating_sub(1)..=crate::process::now_ms() + 1).contains(&started));
        let result = reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":"/tasks stop shell bt-1"}));
        assert_eq!(result["result"]["text"], "bt-1 · killed · Local report");
        assert!(!result.to_string().contains("/tasks stop"));
        assert!(result["result"]["tasks"][0]["started"].is_null());
        assert!(receive(&other).is_empty());
        assert_eq!(app.terminals.lock().unwrap().running(), 0);
    });
}

#[test]
fn task_details_are_private_masked_and_limited_to_the_running_session() {
    with_app("task-details", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let child = crate::agent::subagent::scan_run();
        child.state.lock().unwrap().result = Some(Ok("Review finished\nAPI_KEY=never-return-this".into()));
        app.subagents.lock().unwrap().list.push(Arc::new(child));
        let run = |app: &mut App, text: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":text}));
        let tasks = run(app, "/tasks");
        let row = tasks["result"]["choices"].as_array().unwrap().iter().find(|row| row["command"] == "/tasks show agent sa-1").expect("task detail");
        let details = run(app, row["command"].as_str().unwrap());
        let text = details["result"]["text"].as_str().unwrap();
        assert!(text.contains("Review finished") && text.contains("[secret]"));
        assert!(!text.contains("never-return-this"));
        app.todos.lock().unwrap().apply(&json!({"action":"create","subject":"Check details","description":"Private note\nAPI_KEY=never-return-this"})).unwrap();
        let todos = run(app, "/todos");
        let text = todos["result"]["text"].as_str().unwrap();
        assert!(text.contains("Check details") && text.contains("Private note") && text.contains("[secret]"));
        assert!(!text.contains("never-return-this"));
        app.subagents.lock().unwrap().list.clear();
        for stale in ["/tasks show agent sa-1", "/tasks show job ..", "/tasks show shell /tmp/file", "/tasks stop session 1"] {
            assert!(run(app, stale)["error"].is_string());
        }
        assert!(receive(&other).is_empty() && app.panel.is_none());
    });
}

#[test]
fn git_offers_diffs_only_for_files_still_listed_in_the_checkout() {
    with_app("git", |app| {
        let git = |args: &[&str]| assert!(crate::process::command("git").args(args).current_dir(&app.cwd).output().unwrap().status.success());
        git(&["init", "-q", "-b", "main"]);
        let path = app.cwd.join("a file.txt");
        std::fs::write(&path, "one\n").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"]);
        std::fs::write(&path, "one\ntwo\nAPI_KEY=never-include-this\n").unwrap();
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, text: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":text}));
        let git = run(app, "/git");
        assert!(git["result"]["text"].as_str().unwrap().contains("a file.txt"));
        let command = git["result"]["choices"][0]["command"].as_str().unwrap();
        let diff = run(app, command);
        assert!(diff["result"]["text"].as_str().unwrap().contains("+two"));
        assert!(!diff.to_string().contains("never-include-this"));
        app.settings.permissions.deny.push("Read(a file.txt)".into());
        assert!(!run(app, "/git").to_string().contains("a file.txt"));
        assert!(run(app, command)["error"].as_str().unwrap().contains("Read permissions"));
        app.settings.permissions.deny.clear();
        std::fs::write(path, "one\n").unwrap();
        assert!(run(app, command)["error"].is_string());
        assert!(run(app, "/git diff [\"/tmp\",\"outside\"]")["error"].is_string());
    });
}

fn receive(lines: &Receiver<String>) -> Vec<Value> {
    lines.try_iter().map(|line| serde_json::from_str(&line).unwrap()).collect()
}

fn send(app: &mut App, message: Value) {
    app.handle(server::from_window(1, true, &message).unwrap());
}

fn start_worker(app: &mut App, messages: Vec<Value>) -> Receiver<Msg> {
    load_models(app);
    app.settings.permission_mode = Mode::Ask;
    let (events, inbox) = mpsc::channel();
    let (commands, work) = mpsc::channel();
    let session = Session::start(&app.sessions_dir, true, &app.cwd, &app.settings.model).unwrap();
    let mut agent = Agent::new(app.client.clone(), &app.settings, app.home.clone(), app.cwd.clone(), session, app.sessions_dir.clone(), None);
    agent.history.messages = messages;
    app.session_id = agent.session.id.clone();
    app.session_path = agent.session.display_path();
    app.plan = agent.plan.clone();
    app.memory_indexes = agent.memory_indexes.clone();
    app.permission_mode = agent.permission_mode.clone();
    app.at_rest = agent.at_rest.clone();
    app.commands = commands;
    app.events = events.clone();
    app.stream.reset(&app.session_id, false, &agent.history.messages, app.cwd.clone(), agent.last_context_tokens);
    worker::spawn_worker(agent, app.settings.clone(), std::thread::spawn(crate::api::Listing::default), ResumeOptions::default(), work, events);
    // It settles on the cached catalog, then again on the lists.
    let mut settled = 0;
    while settled < 2 {
        let msg = inbox.recv_timeout(Duration::from_secs(8)).unwrap();
        settled += usize::from(matches!(msg, Msg::ModelSettled { .. }));
        app.handle(msg);
    }
    rested(app);
    inbox
}

fn rested(app: &App) {
    while !app.at_rest.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_session_sleeps_only_when_a_stop_loses_nothing_and_a_resume_is_the_same() {
    with_app("sleeps", |app| {
        let inbox = start_worker(app, vec![]);
        let path = app.sessions_dir.join(format!("{}.jsonl", app.session_id));
        let used = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000);
        std::fs::File::options().append(true).open(&path).unwrap().set_modified(used).unwrap();
        let resume = app.sleep().unwrap();
        // Elsewhere, as after the stop: here the worker has the session open.
        let stopped = app.home.join("stopped");
        std::fs::create_dir_all(&stopped).unwrap();
        std::fs::copy(&path, stopped.join(path.file_name().unwrap())).unwrap();
        let (_, saved) = Session::resume(&stopped, &app.session_id).unwrap();
        assert_eq!(resume["journal"], saved.journal);
        let config = saved.config.unwrap();
        assert_eq!((config.mode, &config.model, &config.effort), (Mode::Ask, &app.settings.model, &app.settings.thinking));
        assert_eq!(path.metadata().unwrap().modified().unwrap(), used, "agent -c still opens the session used last");

        let call = |name: &str, input: Value, started: Option<Instant>| Item::Tool { id: "t".into(), name: name.into(), input, result: None, progress: None, started, calls: vec![] };
        type Change = Box<dyn Fn(&mut App)>;
        let blockers: Vec<(&str, Change, Change)> = vec![
            ("a turn", Box::new(|app| app.working = Some(Instant::now())), Box::new(|app| app.working = None)),
            ("a draft", Box::new(|app| app.editor.set("half a prompt")), Box::new(|app| app.editor.set(""))),
            ("a pasted image", Box::new(|app| app.images.push(json!({}))), Box::new(|app| app.images.clear())),
            ("a stashed draft", Box::new(|app| app.stashed_draft = Some(StashedDraft { text: "later".into(), pastes: vec![], images: vec![] })), Box::new(|app| app.stashed_draft = None)),
            ("a queued prompt", Box::new(|app| app.queued_commands.push_back(("next".into(), vec![], None))), Box::new(|app| app.queued_commands.clear())),
            (
                "a message from a session",
                Box::new(|app| app.follow_ups.lock().unwrap().push(crate::agent::FollowUp { source: "peer:x".into(), text: "hi".into() })),
                Box::new(|app| app.follow_ups.lock().unwrap().clear()),
            ),
            ("a subagent", Box::new(|app| app.subagents.lock().unwrap().list.push(Arc::new(crate::agent::subagent::scan_run()))), Box::new(|app| app.subagents.lock().unwrap().list.clear())),
            (
                "a scheduled task",
                Box::new(|app| drop(crate::tools::cron::create(&app.crons, &json!({"cron": "0 9 * * *", "prompt": "report"}), &app.follow_ups).unwrap())),
                Box::new(|app| {
                    let mut crons = app.crons.lock().unwrap();
                    let id = crons.jobs()[0].id.clone();
                    crons.cancel(&id).unwrap();
                }),
            ),
            ("an open panel", Box::new(|app| app.panel = Some(Panel::Btw)), Box::new(|app| app.panel = None)),
            ("an orchestrator", Box::new(|app| app.started_by = Some("orch1".into())), Box::new(|app| app.started_by = None)),
            ("unloading turned off", Box::new(|app| app.settings.unload_idle_sessions_after_minutes = 0), Box::new(|app| app.settings.unload_idle_sessions_after_minutes = 30)),
            ("a mode that a resume does not give", Box::new(|app| *app.permission_mode.lock().unwrap() = Mode::FullAccess), Box::new(|app| *app.permission_mode.lock().unwrap() = Mode::Ask)),
            ("another speed", Box::new(|app| app.settings.speed = "fast".into()), Box::new(|app| app.settings.speed = "standard".into())),
            ("trust for this run", Box::new(|app| app.trust_for_run = Some(app.cwd.clone())), Box::new(|app| app.trust_for_run = None)),
            (
                "an approval for the session",
                Box::new(|app| app.grants.lock().unwrap().add_once(&crate::agent::permissions::request_for("Bash", &json!({"command": "npm publish"}), &[]).unwrap())),
                Box::new(|app| *app.grants.lock().unwrap() = Grants::default()),
            ),
            ("a session on another computer", Box::new(move |app| app.push(call("StartSession", json!({"on": "studio"}), Some(Instant::now())))), Box::new(|app| drop(app.entries.pop()))),
            ("an unsaved session", Box::new(|app| app.session_path = None), Box::new(|app| app.session_path = Some("saved".into()))),
        ];
        for (name, block, release) in blockers {
            block(app);
            assert!(app.sleep().is_none(), "{name}");
            release(app);
            assert!(app.sleep().is_some(), "after {name}");
        }
        app.commands.send(Command::Bash { command: "echo hi".into(), keep: true }).unwrap();
        while !matches!(inbox.recv_timeout(Duration::from_secs(8)).unwrap(), Msg::Agent(Event::ToolEnd { .. })) {}
        std::thread::sleep(Duration::from_millis(100));
        assert!(app.sleep().is_none(), "the next prompt takes the output of a ! command along");
    });
}

#[cfg(unix)]
#[test]
fn a_window_stops_its_idle_session_and_is_refused_once_somebody_else_or_a_draft_is_there() {
    use std::io::{BufRead, BufReader, Write};
    with_app("stop-if-idle", |app| {
        let _worker = start_worker(app, vec![]);
        let (events, inbox) = mpsc::channel();
        let socket = app.home.join("s.sock");
        server::listen(&socket, events).unwrap();
        let connect = |hello: Value| {
            let mut stream = crate::local_socket::connect(&socket).unwrap();
            writeln!(stream, "{hello}").unwrap();
            BufReader::new(stream)
        };
        let line = |reader: &mut BufReader<crate::local_socket::Stream>| {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        };
        let wait = || inbox.recv_timeout(Duration::from_secs(5)).unwrap();
        let hello = json!({"protocol": wire::PROTOCOL, "capabilities": ["events", "session_controls"]});
        let mut window = connect(hello.clone());
        app.handle(wait());
        let greeting = line(&mut window);
        let target = json!({"session": app.session_id, "pid": std::process::id()});
        let ask = || connect(json!({"protocol": wire::PROTOCOL, "stop_if_idle": target, "client": greeting["client"], "generation": greeting["generation"]}));
        let refused = |app: &mut App| {
            let mut asked = ask();
            app.handle(wait());
            line(&mut asked)["error"].is_string() && !app.quit
        };
        app.editor.set("half a prompt");
        assert!(refused(app));
        app.editor.set("");

        let other = connect(hello);
        app.handle(wait());
        assert!(refused(app));
        other.get_ref().shutdown(std::net::Shutdown::Both).unwrap();
        app.handle(wait());

        let mut asked = ask();
        // Not through `handle`: it would hang up the children of every test in this process.
        let Msg::StopSession(request) = wait() else { panic!("no question") };
        assert!(request.idle && request.confirm(&app.session_id, |client| app.stream.can_stop_alone(client).then(|| app.sleep())?));
        let answer = line(&mut asked);
        assert_eq!((&answer["stopped"], &answer["resume"]["seq"]), (&target, &json!(app.stream.last_seq())));

        // The server that the next start brings up read the same journal.
        app.stream.journal = answer["resume"]["journal"].as_str().unwrap().into();
        let mut again = connect(json!({"protocol": wire::PROTOCOL, "capabilities": ["events"], "resume": answer["resume"]}));
        app.handle(wait());
        line(&mut again);
        assert_eq!(line(&mut again)["replay"], false);
    });
}

#[test]
fn a_memory_index_over_the_limit_warns_at_start_and_in_status() {
    with_app("memory-limit", |app| {
        for (dir, lines) in [(app.home.join(".agents/memory"), 201), (app.cwd.join(".agents/memory"), 2)] {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("MEMORY.md"), "- note\n".repeat(lines)).unwrap();
        }
        let memory = |app: &App| -> Vec<(String, Style)> {
            let rows = app.status_rows();
            let start = rows.iter().position(|row| text(row).starts_with("Memory:")).unwrap();
            rows[start..].iter().take_while(|row| !text(row).starts_with("MCP")).map(|row| (row[1].text.replace('\\', "/").replace("%USERPROFILE%", "~"), row[1].style)).collect()
        };
        assert_eq!(memory(app), [("Not loaded yet".into(), BRIGHT)]);
        start_worker(app, vec![]);
        let Some(Item::System { source, text, tone: Tone::Warn }) = app.entries.last().map(|entry| &entry.item) else { panic!("no warning") };
        assert!(source == "memory" && text.contains("is over the load limit: 200 of 201 lines loaded"), "{source}: {text}");
        assert_eq!(
            memory(app),
            [
                ("~/.agents/memory/MEMORY.md · 200 of 201 lines loaded, 1406 characters (limit: 200 lines, 25000 characters)".into(), WARN),
                ("~/project/.agents/memory/MEMORY.md · 2 lines, 13 characters".into(), BRIGHT),
            ]
        );
        app.settings.memory_mode = false;
        assert_eq!(memory(app), [("Off".into(), BRIGHT)]);
    });
}

#[test]
fn commands_sent_during_a_turn_run_before_its_next_request_and_the_rest_wait_for_its_end() {
    with_app("between-requests", |app| {
        let model = |id: &str| Model { provider: "anthropic".into(), id: id.into(), accounts: vec!["work".into()], context_window: 200_000, max_tokens: 8192, ..Model::default() };
        std::fs::create_dir_all(app.home.join(".agents/cache")).unwrap();
        std::fs::write(app.home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[model("claude-a"), model("claude-b")])).unwrap();
        let (client, requests) = crate::api::images::tests::fake_anthropic_client(&app.home, &[(400, "{}")]);
        app.settings.model = "claude-a".into();
        assert!(client.load_cached_catalog("claude-a"));
        let session = Session::start(&app.sessions_dir, true, &app.cwd, "claude-a").unwrap();
        let agent = Agent::new(client, &app.settings, app.home.clone(), app.cwd.clone(), session, app.sessions_dir.clone(), None);
        let mode = agent.permission_mode.clone();
        *mode.lock().unwrap() = Mode::Ask;
        let (events, inbox) = mpsc::channel();
        let (commands, work) = mpsc::channel();
        let looser = Settings { model: "claude-b".into(), permission_mode: Mode::FullAccess, ..app.settings.clone() };
        for command in [Command::Prompt("hi".into(), Vec::new(), None), Command::RewindPoints, Command::Apply(Box::new(looser)), Command::Context] {
            commands.send(command).unwrap();
        }
        worker::spawn_worker(agent, app.settings.clone(), std::thread::spawn(crate::api::Listing::default), ResumeOptions::default(), work, events);
        let mut order = Vec::new();
        while order.last() != Some(&"rewind") {
            match inbox.recv_timeout(Duration::from_secs(8)).unwrap() {
                Msg::ModelSettled { .. } => order.push("settled"),
                Msg::Context { .. } => order.push("context"),
                Msg::Done(_) => order.push("done"),
                Msg::RewindPoints(_) => order.push("rewind"),
                _ => {}
            }
        }
        assert_eq!(order, ["settled", "settled", "context", "done", "rewind"]);
        let (_, _, body) = requests.iter().find(|(path, _, _)| path.contains("messages")).unwrap();
        assert_eq!(body["model"], "claude-b", "a new model starts with the next request");
        assert_eq!(*mode.lock().unwrap(), Mode::Ask, "late settings must not undo a stricter mode");
    });
}

#[test]
fn model_lists_that_arrive_in_a_session_change_the_models_sizes_and_not_its_prompt() {
    with_app("late-lists", |app| {
        let model = |max_tokens: u64| Model { provider: "anthropic".into(), id: "claude-a".into(), accounts: vec!["work".into()], context_window: 200_000, max_tokens, ..Model::default() };
        std::fs::create_dir_all(app.home.join(".agents/cache")).unwrap();
        std::fs::write(app.home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[model(8192)])).unwrap();
        let (client, requests) = crate::api::images::tests::fake_anthropic_client(&app.home, &[(400, "{}")]);
        app.settings.model = "claude-a".into();
        assert!(client.load_cached_catalog("claude-a"));
        let session = Session::start(&app.sessions_dir, true, &app.cwd, "claude-a").unwrap();
        let agent = Agent::new(client, &app.settings, app.home.clone(), app.cwd.clone(), session, app.sessions_dir.clone(), None);
        let (events, inbox) = mpsc::channel();
        let (commands, work) = mpsc::channel();
        let (arrive, lists) = mpsc::channel::<()>();
        let listed = std::thread::spawn(move || {
            lists.recv().unwrap();
            crate::api::Listing { models: vec![model(4096)], errors: vec!["lab: offline".into()], load: 1 }
        });
        worker::spawn_worker(agent, app.settings.clone(), listed, ResumeOptions::default(), work, events);
        let next = |wanted: fn(&Msg) -> bool| loop {
            let msg = inbox.recv_timeout(Duration::from_secs(8)).unwrap();
            if wanted(&msg) {
                return msg;
            }
        };
        let turn = || {
            commands.send(Command::Prompt("hi".into(), Vec::new(), None)).unwrap();
            next(|msg| matches!(msg, Msg::Done(_)));
            let (_, _, body) = requests.try_iter().filter(|(path, _, body)| path.contains("messages") && body["tools"].is_array()).last().unwrap();
            body
        };
        let before = turn();
        std::fs::write(app.home.join(".agents/AGENTS.md"), "Edited since the start.").unwrap();
        arrive.send(()).unwrap();
        let Msg::ModelsListed(listing) = next(|msg| matches!(msg, Msg::ModelsListed(_))) else { unreachable!() };
        commands.send(Command::ModelsListed(listing, Box::new(app.settings.clone()))).unwrap();
        let settled = next(|msg| matches!(msg, Msg::ModelSettled { .. }));
        assert!(matches!(settled, Msg::ModelSettled { model: Ok((model, None)), failures, .. } if model == "claude-a" && failures == ["lab: offline"]));
        let after = turn();
        assert_eq!((&before["max_tokens"], &after["max_tokens"]), (&json!(8192), &json!(4096)));
        assert_eq!((&before["system"], &before["tools"]), (&after["system"], &after["tools"]), "a changed prompt loses the cache");
    });
}

#[cfg(unix)]
#[test]
fn plugin_events_follow_clear_resume_and_account_replacement_even_when_model_lists_fail() {
    with_app("plugin-context", |app| {
        let plugin = app.home.join(".agents/plugins/trace");
        std::fs::create_dir_all(&plugin).unwrap();
        let manifest = json!({"version":"1.0.0","command":["sh","-c","cat > events.jsonl"]});
        std::fs::write(plugin.join("plugin.json"), manifest.to_string()).unwrap();
        let session = Session::start(&app.sessions_dir, true, &app.cwd, &app.settings.model).unwrap();
        let original = session.id.clone();
        let agent = Agent::new(app.client.clone(), &app.settings, app.home.clone(), app.cwd.clone(), session, app.sessions_dir.clone(), None);
        let plugins = agent.plugins.clone();
        plugins.sync(&[], &json!({}));
        let (events, inbox) = mpsc::channel();
        let (commands, work) = mpsc::channel();
        worker::spawn_worker(agent, app.settings.clone(), std::thread::spawn(crate::api::Listing::default), ResumeOptions::default(), work, events);
        let deadline = Instant::now() + Duration::from_secs(8);
        let receive = || inbox.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
        assert!(matches!(receive(), Msg::ModelSettled { model: Err(_), .. }));
        commands.send(Command::AccountPicked(None)).unwrap();
        commands.send(Command::AccountReplaced { previous_id: "previous-fixture".into(), account_id: "current-fixture".into() }).unwrap();
        commands.send(Command::PluginEvent("trace".into(), json!({"type":"panel_select","panel":"Sources","id":"report"}))).unwrap();
        commands.send(Command::Clear).unwrap();
        let cleared = loop {
            match receive() {
                Msg::Agent(Event::SessionStarted { id, .. }) => break id,
                Msg::Done(Err(error)) => panic!("{error}"),
                _ => {}
            }
        };
        assert!(!cleared.is_empty() && cleared != original);
        commands.send(Command::Resume(original.clone())).unwrap();
        loop {
            match receive() {
                Msg::Resumed { id, .. } => {
                    assert_eq!(id, original);
                    break;
                }
                Msg::Done(Err(error)) => panic!("{error}"),
                _ => {}
            }
        }
        let input = loop {
            let input = std::fs::read_to_string(plugin.join("events.jsonl")).unwrap_or_default();
            if input.ends_with('\n') && input.lines().count() >= 6 {
                break input;
            }
            assert!(Instant::now() < deadline, "missing events: {input}");
            std::thread::sleep(Duration::from_millis(10));
        };
        plugins.sync(&["trace".into()], &json!({}));
        let events: Vec<Value> = input.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let types = ["session_start", "account_change", "account_replace", "panel_select", "session_start", "session_start"];
        assert_eq!(events.len(), types.len());
        for (index, (row, kind)) in events.iter().zip(types).enumerate() {
            assert_eq!(row["method"], "event");
            assert_eq!(row["params"]["type"], kind);
            let context = &row["params"]["context"];
            for key in ["provider", "accountName", "accountId", "accountUsage"] {
                assert!(context.get(key).is_some_and(Value::is_null), "{row}");
            }
            assert_eq!(context["model"], app.settings.model);
            assert_eq!(context["cwd"], json!(app.cwd));
            assert_eq!(context["sessionId"], if index == 4 { cleared.as_str() } else { original.as_str() });
        }
        assert_eq!(events[2]["params"]["previousAccountId"], "previous-fixture");
        assert_eq!(events[2]["params"]["accountId"], "current-fixture");
        assert_eq!(events[3]["params"]["panel"], "Sources");
        assert_eq!(events[3]["params"]["id"], "report");
    });
}

fn reply(app: &mut App, inbox: &Receiver<Msg>, lines: &Receiver<String>, control: Value) -> Value {
    send(app, json!({"control":control}));
    let start = Instant::now();
    loop {
        if let Some(reply) = receive(lines).into_iter().find(|line| line["control"]["id"] == control["id"]) {
            return reply["control"].clone();
        }
        let remaining = Duration::from_secs(5).saturating_sub(start.elapsed());
        assert!(!remaining.is_zero(), "control was never answered");
        app.handle(inbox.recv_timeout(remaining).expect("control was never answered"));
    }
}

#[cfg(unix)]
#[test]
fn a_restart_refuses_stale_settings_and_preserves_a_terminal_draft_during_the_update() {
    with_app("restart", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":command}));
        let confirmation = |app: &mut App| run(app, "/reload")["result"]["choices"][0]["command"].as_str().unwrap().to_string();
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        app.editor.insert("still typing");
        assert!(run(app, "/reload")["error"].is_string());
        assert_eq!(app.editor.text(), "still typing");
        app.editor = Editor::new();
        let stale = confirmation(app);
        app.settings.model = "openai-codex/b".into();
        assert!(run(app, &stale)["error"].is_string());
        assert!(sent.try_recv().is_err());
        let command = confirmation(app);
        assert_eq!(run(app, &command)["result"]["reloading"], true);
        assert!(matches!(sent.try_recv(), Ok(Command::Reload { .. })));
        app.editor.insert("typed during download");
        app.handle(Msg::Reload(crate::process::command("true")));
        assert!(!app.quit && app.reload.is_none() && app.working.is_none());
        assert_eq!(app.editor.text(), "typed during download");
        let events = receive(&lines);
        assert!(events.iter().any(|line| line["turn"] == "end" && line["error"].is_string()));
        assert!(events.iter().all(|line| line.get("reloading").is_none()));
        // A terminal message can already be in the same batch, immediately after the worker's reply.
        app.editor = Editor::new();
        let command = confirmation(app);
        assert_eq!(run(app, &command)["result"]["reloading"], true);
        let (sender, pending) = mpsc::channel();
        sender.send(Msg::Reload(crate::process::command("true"))).unwrap();
        sender.send(Msg::Input(2, Input::Paste("late draft".into()))).unwrap();
        drop(sender);
        assert!(event_loop(app, &pending).is_err(), "disconnected without restarting");
        assert!(!app.quit && app.reload.is_none() && app.working.is_none());
        assert_eq!(app.editor.text(), "late draft");
    });
}

#[test]
fn a_replacement_replay_delivers_the_new_sessions_options_once() {
    with_app("replacement-options", |app| {
        load_models(app);
        *app.permission_mode.lock().unwrap() = Mode::Ask;
        let lines = watch(app, 1);
        let check = |expected: &str| {
            let opening = receive(&lines);
            assert_eq!(opening[0]["replay"], true);
            let modes = opening.iter().filter_map(|line| line["update"]["configOptions"].as_array()).flatten().filter(|row| row["id"] == "mode").collect::<Vec<_>>();
            assert_eq!(modes.len(), 1);
            assert_eq!(modes[0]["currentValue"], expected);
        };
        *app.plan.lock().unwrap() = Plan::Drafting;
        app.handle(Msg::Resumed { id: "older".into(), path: None, messages: vec![], context_tokens: 0, spent: Spent::default(), notice: None, accounts: Default::default() });
        check("plan");
        *app.plan.lock().unwrap() = Plan::Off;
        app.handle(Msg::Agent(Event::SessionStarted { id: "fresh".into(), path: None }));
        check("ask");
    });
}

#[test]
fn an_interrupted_downgrade_cannot_drop_the_plan_and_restore_the_old_full_access() {
    with_app("torn-mode", |app| {
        let session = Session::start(&app.sessions_dir, true, &app.cwd, "m").unwrap();
        let path = session.path.as_deref().unwrap();
        session.save_options(Mode::FullAccess, "m", "high", Some(&Plan::Drafting)).unwrap();
        session.save_options(Mode::Ask, "m", "high", Some(&Plan::Off)).unwrap();
        let mut bytes = std::fs::read(path).unwrap();
        bytes.truncate(bytes.len() - 3);
        std::fs::write(path, bytes).unwrap();
        let interrupted = Session::history(path).unwrap();
        assert_eq!((interrupted.plan, interrupted.config.unwrap().mode), (Plan::Drafting, Mode::Ask));
        session.save_options(Mode::Ask, "m", "high", Some(&Plan::Off)).unwrap();
        let repaired = Session::history(path).unwrap();
        assert_eq!((repaired.plan, repaired.config.unwrap().mode), (Plan::Off, Mode::Ask));
    });
}

#[test]
fn failed_session_writes_leave_permissions_plan_model_and_effort_unchanged() {
    with_app("failed-option", |app| {
        load_models(app);
        app.settings.permission_mode = Mode::Ask;
        app.settings.thinking = "high".into();
        let mut session = Session::start(&app.sessions_dir, false, &app.cwd, &app.settings.model).unwrap();
        session.path = Some(app.cwd.clone());
        let mut agent = Agent::new(app.client.clone(), &app.settings, app.home.clone(), app.cwd.clone(), session, app.sessions_dir.clone(), None);
        let (events, inbox) = mpsc::channel();
        use controls::Choice;
        for choice in [Choice::Mode(Mode::FullAccess), Choice::Plan, Choice::Model("openai-codex/b".into()), Choice::Effort("low".into())] {
            let change = controls::Work::SetOption(choice, Box::new(app.settings.clone()));
            let error = change.run(&mut agent, &events, None).unwrap_err();
            assert!(error.contains("Cannot open") || error.contains("Cannot write"), "{error}");
            assert_eq!(*agent.permission_mode.lock().unwrap(), Mode::Ask);
            assert_eq!(*agent.plan.lock().unwrap(), Plan::Off);
            assert_eq!(agent.model, app.settings.model);
            assert_eq!(agent.effort, app.settings.thinking);
            assert!(inbox.try_recv().is_err());
        }
    });
}

#[test]
fn choices_are_live_private_to_the_session_and_limited_to_offered_values() {
    with_app("picker", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let (legacy, old) = server::Watcher::fake(3);
        app.handle(Msg::Watching(legacy, None));
        assert!(receive(&old).iter().all(|line| line.get("update").is_none()));
        let settings_path = app.home.join(".agents/settings.json");
        let settings = std::fs::read(&settings_path).ok();
        let change = |option: &str, value: &str| json!({"id":42,"method":"set_option","option":option,"value":value});
        // A managed ChatGPT account does not offer a service tier, even to a stale picker.
        assert!(reply(app, &inbox, &lines, change("speed", "fast"))["error"].is_string());
        for bad in [change("mode", "yolo"), change("model", "openai-codex/fake"), change("model", "openai-codex/unavailable"), change("effort", "medium"), change("permission", "full-access")] {
            assert!(reply(app, &inbox, &lines, bad)["error"].is_string());
        }
        app.working = Some(Instant::now());
        assert!(reply(app, &inbox, &lines, change("mode", "full-access"))["error"].is_string());
        app.working = None;
        app.queued_commands.push_back(("/help".into(), Vec::new(), None));
        let waiting = reply(app, &inbox, &lines, change("effort", "low"));
        assert!(waiting["error"].as_str().unwrap().starts_with("The session is busy."));
        app.queued_commands.clear();
        assert!(receive(&other).is_empty());
        assert_eq!(*app.permission_mode.lock().unwrap(), Mode::Ask);
        for (option, value) in [("model", "openai-codex/b"), ("effort", "low"), ("mode", "plan"), ("mode", "ask")] {
            let result = reply(app, &inbox, &lines, change(option, value));
            assert!(result["result"]["text"].is_string(), "{result}");
            let updates = receive(&other);
            assert_eq!(updates.len(), 1);
            let config = &updates[0]["update"]["configOptions"];
            assert!(!config.to_string().contains("openai-codex/unavailable"));
            let changed = config.as_array().unwrap().iter().find(|v| v["id"] == option).unwrap();
            assert_eq!(changed["currentValue"], value);
            assert!(updates[0].get("seq").is_none());
            assert!(receive(&old).is_empty());
        }
        assert_eq!(app.settings.model, "openai-codex/b");
        assert_eq!(app.settings.thinking, "low");
        assert_eq!(std::fs::read(&settings_path).ok(), settings);
        let session = Session::history(Path::new(app.session_path.as_ref().unwrap())).unwrap();
        let config = session.config.unwrap();
        assert_eq!(config.model, app.settings.model);
        assert_eq!(config.effort, app.settings.thinking);
        assert_eq!(config.mode, Mode::Ask);
        assert_eq!(session.plan, Plan::Off);
    });
}

#[test]
fn a_rewind_validates_its_target_and_replays_before_returning_the_private_draft() {
    with_app("rewind", |app| {
        let messages = ["one", "two"].map(|text| json!({"role":"user","content":[{"type":"text","text":text}]}));
        let inbox = start_worker(app, messages.to_vec());
        app.editor.insert("typing");
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let rewind = |nth: u64, files: bool, expected: &str| json!({"id":42,"method":"rewind","nth":nth,"files":files,"expected":expected});
        for bad in
            [rewind(2, false, "three"), rewind(0, true, "wrong"), json!({"id":42,"method":"rewind","nth":0,"files":"false"}), json!({"id":42,"method":"rewind","nth":0,"files":true,"scope":"all"})]
        {
            assert!(reply(app, &inbox, &lines, bad)["error"].is_string());
        }
        assert!(receive(&other).is_empty());
        for (nth, files, expected) in [(1, false, "two"), (0, true, "one")] {
            let result = reply(app, &inbox, &lines, rewind(nth, files, expected));
            assert_eq!(result["result"]["draft"], expected, "{result}");
            assert_eq!(app.editor.text(), "typing");
            let replay = receive(&other);
            assert_eq!(replay[0]["replay"], true);
            assert_eq!(replay.iter().filter(|line| line["turn"] == "start").count(), nth as usize);
            assert_eq!(replay[replay.len() - 3]["live"], true);
            assert_eq!(replay.last().unwrap()["update"]["sessionUpdate"], "config_option_update");
            assert!(replay.iter().all(|line| line.get("control").is_none()));
        }
    });
}

#[test]
fn a_window_restores_only_the_code_or_replaces_the_tail_with_a_summary() {
    with_app("rewind-scope", |app| {
        let messages = ["one", "two"].map(|text| json!({"role":"user","content":[{"type":"text","text":text}]}));
        // A refusal at once: Windows tries a server that is gone for longer than `reply` waits.
        app.client = crate::api::images::tests::fake_codex_client(&app.home, &[(400, "{}")]).0;
        let inbox = start_worker(app, messages.to_vec());
        let lines = watch(app, 1);
        let code = json!({"id":42,"method":"rewind","nth":1,"scope":"code","expected":"two"});
        let result = reply(app, &inbox, &lines, code);
        assert_eq!(result["result"], json!({"text":"Kept the conversation. Files are not tracked outside a git repo.","draft":null}));
        let prompts = |app: &App| app.entries.iter().filter(|entry| matches!(entry.item, Item::User(_))).count();
        app.push(Item::User("one".into()));
        let before = prompts(app);
        // The model of this test refuses, so the conversation must survive a summary that never came.
        let summary = json!({"id":43,"method":"rewind","nth":1,"scope":"summary","expected":"two"});
        assert!(reply(app, &inbox, &lines, summary)["error"].is_string());
        assert_eq!(prompts(app), before);
        // The Stop of an earlier turn does not end the request; one sent while it runs does, though no turn is running.
        app.abort.store(true, Ordering::Relaxed);
        send(app, json!({"control":{"id":44,"method":"rewind","nth":1,"scope":"summary","expected":"two"}}));
        assert!(app.working.is_none() && !app.abort.load(Ordering::Relaxed));
        send(app, json!({"cancel":true}));
        assert!(app.abort.load(Ordering::Relaxed));
    });
}

#[test]
fn a_window_reads_the_place_and_the_release_and_moves_only_to_a_folder() {
    with_app("cd", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":command}));
        assert_eq!(run(app, "/pwd")["result"]["text"], app.cwd.display().to_string());
        assert!(run(app, "/release-notes")["result"]["text"].as_str().unwrap().contains(&format!("/releases/tag/v{}", env!("CARGO_PKG_VERSION"))));
        std::fs::write(app.cwd.join("file.txt"), "").unwrap();
        std::fs::create_dir(app.cwd.join("other")).unwrap();
        for (command, error) in [("/cd", "Usage: /cd <path>"), ("/cd missing", "Cannot open missing"), ("/cd file.txt", "is not a directory.")] {
            assert!(run(app, command)["error"].as_str().unwrap().contains(error), "{command}");
        }
        let start = app.cwd.clone();
        app.working = Some(Instant::now());
        assert!(run(app, "/cd other")["error"].is_string(), "a move waits for the turn");
        app.working = None;
        let moved = run(app, "/cd other");
        assert_eq!(moved["result"]["cwd"], crate::process::canonicalize(start.join("other")).unwrap().display().to_string(), "{moved}");
        while let Ok(event) = inbox.recv_timeout(Duration::from_millis(100)) {
            app.handle(event);
        }
        assert_eq!(app.cwd, crate::process::canonicalize(start.join("other")).unwrap());
    });
}

#[test]
fn a_window_starts_init_with_the_users_own_prompt_once_the_turn_ends() {
    with_app("init", |app| {
        load_models(app);
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        let lines = watch(app, 1);
        let run = |app: &mut App| {
            send(app, json!({"control":{"id":8,"method":"command","text":"/init the API folder"}}));
            receive(&lines).into_iter().find(|line| line["control"]["id"] == 8).unwrap()["control"].clone()
        };
        app.working = Some(Instant::now());
        assert!(run(app)["error"].as_str().unwrap().contains("busy"));
        app.working = None;
        assert_eq!(run(app)["result"]["started"], true);
        let prompt = |sent: &Receiver<Command>| sent.try_iter().find_map(|command| if let Command::Prompt(text, ..) = command { Some(text) } else { None }).unwrap();
        let built_in = prompt(&sent);
        assert!(built_in.contains("AGENTS.md") && built_in.contains("the API folder"), "{built_in}");
        app.working = None;
        std::fs::create_dir_all(app.home.join(".agents/prompts")).unwrap();
        std::fs::write(app.home.join(".agents/prompts/init.md"), "Write AGENTS.md my way: $ARGUMENTS").unwrap();
        app.load_skills_and_prompts();
        assert_eq!(run(app)["result"]["started"], true);
        assert_eq!(prompt(&sent), "Write AGENTS.md my way: the API folder");
    });
}

#[test]
fn a_window_reads_status_and_hooks_and_switches_vim_and_the_sandbox_during_a_turn() {
    with_app("shell-settings", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":command}));
        app.working = Some(Instant::now());
        app.editor.insert("typing");
        let status = run(app, "/status")["result"]["text"].as_str().unwrap().to_string();
        for row in ["Version", "Session ID", "Model", "Account", "Permissions", "MCP servers", "Context"] {
            assert!(status.contains(row), "{row} is missing from {status}");
        }
        assert!(status.contains(env!("CARGO_PKG_VERSION")));

        assert!(run(app, "/hooks")["result"]["text"].as_str().unwrap().contains("No lifecycle hooks"));
        app.settings.hooks =
            json!({"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"./check.sh"}]}],"Stop":[{"hooks":[{"type":"command","command":"curl -H token=example-private"}]}]});
        app.settings.before_tool = vec![crate::settings::ToolHook { matches: "Edit".into(), command: "./lint.sh".into() }];
        let hooks = run(app, "/hooks")["result"]["text"].as_str().unwrap().to_string();
        assert!(hooks.contains("- PreToolUse [Bash] (settings): ./check.sh") && hooks.contains("- before_tool [Edit]: ./lint.sh"), "{hooks}");
        assert!(!hooks.contains("example-private"), "{hooks}");

        let saved = |app: &App| crate::settings::load(&app.home).unwrap();
        for (mode, on) in [("vim", true), ("normal", false)] {
            let _ = receive(&lines);
            send(app, json!({"control":{"id":9,"method":"command","text":"/vim"}}));
            let sent = receive(&lines);
            assert!(sent.iter().any(|line| line["control"]["result"]["text"].as_str().is_some_and(|text| text.starts_with("Vim mode"))), "{sent:?}");
            assert!(sent.iter().any(|line| line["update"]["_meta"]["agent"]["transcript"]["vim"] == on), "the window's composer follows: {sent:?}");
            assert_eq!(saved(app).editor_mode, mode);
        }

        let report = run(app, "/sandbox");
        assert!(report["result"]["text"].as_str().unwrap().starts_with("mode: off"));
        let choices = report["result"]["choices"].as_array().unwrap().iter().map(|row| row["command"].as_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(choices, ["/sandbox workspace-write", "/sandbox read-only", "/sandbox network on"]);
        assert!(run(app, "/sandbox read-only")["result"]["text"].as_str().unwrap().starts_with("mode: read-only"));
        assert!(run(app, "/sandbox network on")["result"]["text"].as_str().unwrap().contains("network: allowed"));
        assert!(run(app, "/sandbox everything")["error"].as_str().unwrap().contains("Unknown sandbox mode"));
        assert_eq!((saved(app).sandbox.mode, saved(app).sandbox.network), (crate::tools::sandbox::Mode::ReadOnly, true));
        assert_eq!(app.editor.text(), "typing");

        let (mut limited, limited_lines) = server::Watcher::fake(2);
        limited.controls = true;
        limited.limit = controls::Limit::parse("ask");
        app.handle(Msg::Watching(limited, None));
        let _ = receive(&limited_lines);
        app.settings.permission_mode = Mode::Ask;
        app.handle(server::from_window(2, true, &json!({"control":{"id":9,"method":"command","text":"/sandbox off"}})).unwrap());
        let refused = receive(&limited_lines);
        assert!(refused.iter().any(|line| line["control"]["error"].as_str().is_some_and(|error| error.contains("unmanaged terminal"))), "{refused:?}");
        assert_eq!(saved(app).sandbox.mode, crate::tools::sandbox::Mode::ReadOnly);
    });
}

#[test]
fn a_window_lists_creates_and_edits_subagents_but_only_reads_an_untrusted_projects() {
    with_app("agents", |app| {
        let inbox = start_worker(app, vec![]);
        let (mut viewer, lines) = server::Watcher::fake(1);
        viewer.controls = true;
        viewer.documents = true;
        app.handle(Msg::Watching(viewer, None));
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":command}));
        let save = |app: &mut App, ticket: &Value, text: &str| reply(app, &inbox, &lines, json!({"method":"save_memory","id":11,"ticket":ticket,"text":text}));
        assert!(run(app, "/agents")["result"]["text"].as_str().unwrap().starts_with("No custom subagents found"));
        assert_eq!(run(app, "/agents new")["result"]["draft"], "/agents new ");
        assert!(run(app, "/agents new ../..")["error"].is_string());

        let created = run(app, "/agents new reviewer");
        let file = app.home.join(".agents/agents/reviewer.md");
        let document = &created["result"]["document"];
        assert_eq!(document["title"], "Edit subagent", "{created}");
        assert_eq!(document["content"], std::fs::read_to_string(&file).unwrap());
        let edited = "---\nname: reviewer\ndescription: Reads diffs\ntools: Read\n---\nReview.\n";
        assert_eq!(save(app, &document["ticket"], edited)["result"]["text"], "Saved the subagent.");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);
        assert!(save(app, &document["ticket"], "again")["error"].is_string(), "a ticket saves once");

        // A definition under a name in use opens that one, and a file changed meanwhile is never overwritten.
        let again = run(app, "/agents new Reviewer")["result"]["document"].clone();
        assert_eq!(again["content"], edited);
        std::fs::write(&file, "changed elsewhere").unwrap();
        assert!(save(app, &again["ticket"], "mine")["error"].as_str().unwrap().contains("changed on disk"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed elsewhere");

        let project = app.cwd.join(".claude/agents");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("tester.md"), "---\nname: tester\ndescription: Runs tests\n---\nTest.\n").unwrap();
        let list = run(app, "/agents");
        assert!(list["result"]["text"].as_str().unwrap().contains("tester (claude-project) [skipped: untrusted project]"), "{list}");
        let labels = list["result"]["choices"].as_array().unwrap().iter().map(|row| row["label"].as_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(labels, ["Edit reviewer · global", "Create a subagent", "Review project trust"]);
        assert!(run(app, "/agents edit tester")["error"].as_str().unwrap().contains("not trusted"));
        app.settings.trusted_projects.push(crate::agent::prompt::trust_root(&app.cwd).display().to_string());
        assert!(run(app, "/agents edit tester")["result"]["document"]["ticket"].is_u64());
        assert!(run(app, "/agents edit nobody")["error"].as_str().unwrap().contains("nobody"));
        *app.plan.lock().unwrap() = Plan::Drafting;
        assert!(run(app, "/agents edit tester")["result"].get("document").is_none(), "plan mode only reads");
        assert!(run(app, "/agents new other")["error"].is_string());
        assert!(!app.home.join(".agents/agents/other.md").exists());
    });
}

#[test]
fn a_window_allows_a_denied_call_by_number_or_choice_and_removes_a_session_approval() {
    with_app("auto-review", |app| {
        load_models(app);
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| {
            send(app, json!({"control":{"id":8,"method":"command","text":command}}));
            receive(&lines).into_iter().find(|line| line["control"]["id"] == 8).unwrap()["control"].clone()
        };
        let bash = |command: &str| crate::agent::permissions::request_for("Bash", &json!({"command": command}), &[]).unwrap();
        let deny = |app: &mut App, command: &str| app.agent_event(Event::Reviewed { allowed: false, reason: "no".into(), request: bash(command) });
        assert!(run(app, "/auto-review")["result"]["text"].as_str().unwrap().contains("denied no calls"));
        deny(app, "npm publish");
        deny(app, "rm -rf dist");
        let list = run(app, "/auto-review");
        let rows = list["result"]["choices"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 4, "{list}");
        assert_eq!(rows[0]["label"], "Allow once · Command: rm -rf dist");
        for command in ["/auto-review 0", "/auto-review 3", "/auto-review 1 always", "/auto-review call-0"] {
            assert_eq!(run(app, command)["error"], "Usage: /auto-review <1-2> [once|session]", "{command}");
        }
        // A newer denial renumbers the list. The choice still names the call it was drawn for.
        deny(app, "git push --force");
        app.working = Some(Instant::now());
        app.accepts_follow_ups = true;
        assert_eq!(run(app, rows[3]["command"].as_str().unwrap())["result"]["text"], "Allowed. The agent was asked to retry the call.");
        assert!(app.steering.lock().unwrap().iter().any(|(text, _, _)| text.contains("for this session")));
        assert!(app.grants.lock().unwrap().allows(&bash("npm publish")) && !app.grants.lock().unwrap().allows(&bash("rm -rf dist")));
        app.steering.lock().unwrap().clear();
        app.working = None;
        assert_eq!(run(app, "/auto-review 1")["result"]["started"], true);
        assert!(matches!(sent.try_iter().last(), Some(Command::Prompt(text, ..)) if text.contains("once") && !text.contains("git push")));
        app.working = None;
        let mut grants = app.grants.lock().unwrap();
        assert!(grants.allows(&bash("git push --force")));
        grants.spend_once(&bash("git push --force"));
        assert!(!grants.allows(&bash("git push --force")), "a number allows the call once");
        drop(grants);
        let modes = run(app, "/permissions");
        let approval = modes["result"]["choices"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(approval["label"], "Remove session approval · bash:npm publish", "{modes}");
        let revoke = approval["command"].as_str().unwrap();
        assert!(run(app, revoke)["result"]["text"].as_str().unwrap().contains("removed"));
        assert!(!app.grants.lock().unwrap().allows(&bash("npm publish")));
        assert!(run(app, revoke)["error"].as_str().unwrap().contains("no longer active"));
    });
}

#[test]
fn terminal_images_keep_their_names_and_send_the_local_path_to_the_model_but_not_to_windows() {
    with_app("terminal-images", |app| {
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        let lines = watch(app, 1);
        app.images = vec![Value::Null, json!({"type":"image", "source":{"data":"AA"}, DROPPED_PATH:"/private/location/dropped.png"}), json!({"type":"image","source":{"data":"BB"}})];
        app.submit("Look at [Image #2] and [Image #3].".into(), false);
        let events = receive(&lines);
        assert_eq!(events.last().unwrap()["attachments"], json!(["dropped.png", "Image 3"]));
        assert!(!json!(events).to_string().contains("/private/location"));
        let Ok(Command::Prompt(_, images, Some(display))) = sent.try_recv() else { panic!("no display metadata") };
        assert_eq!(display.attachments, ["dropped.png", "Image 3"]);
        assert_eq!(images.len(), 2);
        assert_eq!(images[0][DROPPED_PATH], "/private/location/dropped.png");
    });
}

#[test]
fn a_window_can_pause_a_running_goal_without_steering_or_replacing_the_terminal_panel() {
    with_app("goal-control", |app| {
        let lines = watch(app, 1);
        app.working = Some(Instant::now());
        app.panel = Some(Panel::Todos { index: 0 });
        *app.goal.lock().unwrap() = Some(Goal::new("Continue until done", None));
        for action in ["pause", "done", "stop"] {
            send(app, json!({"control":{"method":"command","id":9,"text":format!("/goal {action}")}}));
            let result = &receive(&lines)[0]["control"]["result"];
            assert!(result["text"].is_string() && result.get("started").is_none(), "{result}");
            assert!(matches!(app.panel, Some(Panel::Todos { .. })));
            assert!(app.working.is_some() && app.queued_commands.is_empty() && app.steering.lock().unwrap().is_empty());
        }
        assert!(app.goal.lock().unwrap().is_none());
    });
}

#[test]
fn rejected_prompts_are_private_and_never_steer_or_steal_a_terminal_draft() {
    with_app("prompt", |app| {
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        app.editor.insert("typing ");
        app.attach(Ok(json!({"terminal": true})));
        app.scroll = 7;
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let prompt = json!({"prompt": [{"type":"text", "text":"look"}], "id":12});
        send(app, prompt.clone());
        assert!(receive(&lines)[0]["control"]["error"].is_string(), "no model yet");
        load_models(app);
        let image = json!({"type":"image", "data":crate::image::base64(&crate::image::tests::PIXEL)});
        for blocks in [
            json!([]),
            json!([image, {"type":"image","data":"?"}]),
            json!([{"type":"text","text":"/help"}]),
            json!([{"type":"text","text":"!pwd"}]),
            json!([{"type":"resource","resource":{"uri":"file:///empty.md"}}]),
            json!([{"type":"resource_link","name":"missing URL"}]),
            json!([{"type":"audio","data":"not supported"}]),
            json!([{"type":"text","_meta":{"adeContext":true}},{"type":"text","text":"missing context"}]),
        ] {
            send(app, json!({"prompt":blocks,"id":13}));
            let reply = receive(&lines);
            assert_eq!(reply[0]["control"]["id"], 13);
            assert!(reply[0]["control"]["error"].is_string());
        }
        assert!(sent.try_recv().is_err());
        assert!(receive(&other).is_empty());
        send(app, json!({"prompt":[{"type":"text", "text":"look"},image],"id":14}));
        let Ok(Command::Prompt(text, images, _)) = sent.try_recv() else { panic!("no prompt") };
        assert_eq!(text, "look");
        assert_eq!(images.len(), 1);
        assert_eq!(images[0]["source"]["data"], image["data"]);
        let accepted = receive(&lines);
        assert_eq!(accepted, receive(&other));
        assert_eq!(accepted.last().unwrap()["turn"], "start");
        assert_eq!(accepted.last().unwrap()["by"], 1);
        assert!(accepted.iter().all(|line| line.get("control").is_none()));
        send(app, prompt);
        let busy = receive(&lines);
        assert_eq!(busy[0]["control"]["id"], 12);
        assert!(busy[0]["control"]["error"].is_string());
        assert!(receive(&other).is_empty());
        assert!(app.queued_commands.is_empty() && app.steering.lock().unwrap().is_empty());
        assert_eq!(app.images, [json!({"terminal":true})]);
        assert_eq!(app.editor.text(), "typing [Image #1] ");
        assert_eq!(app.scroll, 7);
    });
}

#[test]
fn steering_and_queue_are_explicit_and_never_start_a_turn() {
    with_app("steer", |app| {
        let lines = watch(app, 1);
        let (commands, _sent) = mpsc::channel();
        app.commands = commands;
        app.start(Command::Handoff(None));
        send(app, json!({"control":{"method":"queue","id":2,"text":"wrong session"}}));
        assert_eq!(receive(&lines).last().unwrap()["control"]["error"], "A command is running, not a turn. Send the message when it ends.");
        app.handle(Msg::FreshPrompt("new session".into()));
        let _ = receive(&lines);
        for (method, text) in [("steer", "first"), ("queue", "next")] {
            send(app, json!({"control":{"method":method, "id":3, "text":text}}));
            assert!(receive(&lines)[0]["control"]["result"]["text"].is_string());
        }
        assert_eq!(app.steering.lock().unwrap().as_slice(), [("first".into(), vec![], Some(1))]);
        assert_eq!(app.queued_commands, [("next".into(), vec![], Some(1))]);
        for text in ["/login private", "!echo", "out of order"] {
            send(app, json!({"control":{"method":"steer","id":4,"text":text}}));
            assert!(receive(&lines)[0]["control"]["error"].is_string());
        }
        app.working = None;
        send(app, json!({"control":{"method":"queue","id":5,"text":"after"}}));
        assert_eq!(receive(&lines)[0]["control"]["error"], "The turn already ended. Send the message as a new prompt.");
        assert_eq!(app.queued_commands.len(), 1);
    });
}

#[test]
fn an_immediate_stop_reaches_the_worker_and_only_the_next_dispatched_turn_clears_it() {
    with_app("instant-stop", |app| {
        let session = Session::start(&app.sessions_dir, false, &app.cwd, "m").unwrap();
        let mut agent = Agent::new(app.client.clone(), &app.settings, app.home.clone(), app.cwd.clone(), session, app.sessions_dir.clone(), None);
        agent.interactive = true;
        agent.tools = json!([]);
        app.abort = agent.abort.clone();
        let (commands, work) = mpsc::channel();
        app.commands = commands;
        let lines = watch(app, 1);
        app.start(Command::Prompt("first".into(), Vec::new(), None));
        send(app, json!({"cancel":true}));
        app.start(Command::Prompt("next".into(), Vec::new(), None));
        assert!(app.abort.load(Ordering::Relaxed) && app.deferred_commands.len() == 1);
        // Delay dequeue until after Stop. This home has no account, so neither branch calls a provider.
        let Command::Prompt(text, ..) = work.try_recv().unwrap() else { panic!("missing prompt") };
        let result = agent.pursue(&text, &mut |_| {});
        assert!(app.abort.load(Ordering::Relaxed));
        app.handle(Msg::Done(result));
        assert!(receive(&lines).iter().any(|line| line["stopReason"] == "cancelled"));
        let next = app.deferred_commands.pop_front().unwrap();
        app.start(next);
        assert!(!app.abort.load(Ordering::Relaxed));
        assert!(matches!(work.try_recv(), Ok(Command::Prompt(text, ..)) if text == "next"));
        agent.interactive = false;
        agent.abort.store(true, Ordering::Relaxed);
        agent.pursue("one-shot", &mut |_| {}).unwrap_err();
        assert!(!agent.abort.load(Ordering::Relaxed));
    });
}

#[test]
fn stop_declines_an_open_question_and_a_permission_that_arrives_after_cancellation() {
    with_app("stop", |app| {
        let lines = watch(app, 1);
        app.working = Some(Instant::now());
        let (reply, answers) = mpsc::channel();
        let questions = crate::tools::ask::parse(&json!({"questions":[{"question":"Continue?","header":"Go","options":[{"label":"Yes","description":""},{"label":"No","description":""}]}]})).unwrap();
        app.handle(Msg::Agent(Event::Ask { questions, files: None, reply }));
        let waiting = app.stream.waiting.clone().unwrap();
        send(app, json!({"cancel":true}));
        send(app, json!({"cancel":true}));
        assert_eq!(answers.try_recv().unwrap(), (vec![], vec![]));
        assert_eq!(receive(&lines).iter().filter(|line| line["resolved"] == waiting).count(), 1);
        let (reply, decision) = mpsc::channel();
        let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "Run", detail: "ls".into(), grant: "ls".into() };
        app.handle(Msg::Agent(Event::Permission { call: None, request, reply }));
        assert!(matches!(decision.try_recv(), Ok(Decision::Deny)));
        assert!(app.stream.waiting.is_none() && app.panel.is_none() && receive(&lines).is_empty());
    });
}

fn ask(app: &mut App) -> mpsc::Receiver<(Vec<Option<crate::tools::ask::Answer>>, Vec<Value>)> {
    let (reply, answers) = mpsc::channel();
    let options = ["Yes", "No"].map(|label| json!({"label": label, "description": ""}));
    let questions = crate::tools::ask::parse(&json!({"questions": [{"question": "Continue?", "header": "Go", "options": options}]})).unwrap();
    app.working = Some(Instant::now());
    app.handle(Msg::Agent(Event::Ask { questions, files: None, reply }));
    answers
}

#[test]
fn a_declined_question_leaves_its_typed_answer_in_the_prompt() {
    with_app("question-typed", |app| {
        let answers = ask(app);
        for code in [KeyCode::Char('n'), KeyCode::Char('o')] {
            app.key(code.into());
        }
        app.key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
        app.handle(Msg::Edited { id: 1, text: Some("not yet\n".into()), path: None, unchanged_fast: false, error: None });
        assert!(app.editor.is_empty(), "the external editor's text belongs to the question");
        app.key(KeyCode::Esc.into());
        assert_eq!(answers.try_recv().unwrap(), (vec![], vec![]));
        assert!(app.panel.is_none());
        assert_eq!(app.editor.text(), "not yet");
    });
}

#[test]
fn a_question_waits_for_the_message_being_written() {
    with_app("question-waits", |app| {
        app.editor.set("draft");
        let answers = ask(app);
        let shown = |app: &mut App| app.frame(80, 40).0.iter().map(text).collect::<Vec<_>>().join("\n");
        let screen = shown(app);
        assert!(screen.contains("Send or clear your message to answer · ctrl+s to stash") && screen.contains("❯ draft") && !screen.contains("❯ 1. Yes"), "{screen}");
        app.key(KeyCode::Char('1').into());
        assert_eq!(app.editor.text(), "draft1");
        // A panel a command opens must not drop the question, which would decline it.
        app.editor.set("/todos");
        app.key(KeyCode::Enter.into());
        assert!(matches!(app.panel, Some(Panel::Ask(_))) && answers.try_recv().is_err());
        app.editor.set("");
        assert!(shown(app).contains("❯ 1. Yes"));
        app.key(KeyCode::Char('1').into());
        assert_eq!(answers.try_recv().unwrap().0, [Some(crate::tools::ask::Answer::Picked(0))]);
        app.editor.set("draft");
        let answers = ask(app);
        app.key(KeyCode::Esc.into());
        assert_eq!(answers.try_recv().unwrap(), (vec![], vec![]));
        assert_eq!(app.editor.text(), "draft");
    });
}

fn screen(app: &mut App, width: usize, height: usize) -> Vec<String> {
    let rows: Vec<String> = app.frame(width, height).0.iter().map(text).collect();
    assert!(rows.len() <= height && rows.iter().all(|row| render::width(row) <= width), "{rows:#?}");
    rows
}

#[test]
fn a_long_permission_scrolls_and_keeps_its_options_on_screen() {
    with_app("permission-scroll", |app| {
        let command: Vec<String> = (1..=60).map(|n| format!("echo step-{n}.")).collect();
        let request = crate::agent::permissions::request_for("Bash", &json!({"command": command.join("\n")}), &[]).unwrap();
        let (reply, decision) = mpsc::channel();
        app.handle(Msg::Agent(Event::Permission { call: None, request, reply }));
        let has = |rows: &[String], needle: &str| rows.iter().any(|row| row.contains(needle));
        let rows = screen(app, 80, 24);
        assert!(has(&rows, "step-1.") && !has(&rows, "step-60.") && has(&rows, "→ 1. Yes") && has(&rows, "4. No, and tell") && has(&rows, "esc to deny"), "{rows:#?}");
        let page = app.layout.panel_scroll.unwrap().page;
        assert!(has(&rows, &format!("↓ {} more rows · pgup/pgdn or wheel to scroll", 60 - page)), "{rows:#?}");
        let wheel = MouseEvent { kind: MouseEventKind::ScrollDown, row: 8, column: 5, modifiers: KeyModifiers::NONE };
        app.mouse(wheel);
        assert!(!has(&screen(app, 80, 24), "step-1."));
        for _ in 0..12 {
            app.key(KeyCode::PageDown.into());
        }
        let rows = screen(app, 80, 24);
        assert!(has(&rows, "step-60.") && has(&rows, "→ 1. Yes") && has(&rows, &format!("↑ {} more rows", 60 - page)), "{rows:#?}");
        assert!(decision.try_recv().is_err());
        assert!(!has(&screen(app, 80, 100), "more rows"), "a tall terminal shows it whole");
    });
}

#[test]
fn the_scrollbar_of_a_long_permission_follows_the_mouse() {
    with_app("permission-scrollbar", |app| {
        let command: Vec<String> = (1..=60).map(|n| format!("echo step-{n}.")).collect();
        let request = crate::agent::permissions::request_for("Bash", &json!({"command": command.join("\n")}), &[]).unwrap();
        let (reply, decision) = mpsc::channel();
        app.handle(Msg::Agent(Event::Permission { call: None, request, reply }));
        let rows = screen(app, 80, 24);
        let has = |rows: &[String], needle: &str| rows.iter().any(|row| row.contains(needle));
        let thumb = rows.iter().rposition(|row| row.ends_with('╷')).unwrap() as u16;
        let mouse = |kind, row| MouseEvent { kind, row, column: 79, modifiers: KeyModifiers::NONE };
        app.mouse(mouse(MouseEventKind::Moved, thumb));
        assert!(screen(app, 80, 24)[thumb as usize].ends_with('▗'));
        app.mouse(mouse(MouseEventKind::Down(MouseButton::Left), thumb));
        app.mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 23));
        assert!(has(&screen(app, 80, 24), "step-60."));
        app.mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 0));
        assert!(has(&screen(app, 80, 24), "step-1."));
        app.mouse(mouse(MouseEventKind::Up(MouseButton::Left), 0));
        assert!(app.scroll == 0 && decision.try_recv().is_err());
    });
}

#[test]
fn a_click_picks_an_option_of_a_permission_or_question_and_hovering_only_marks_it() {
    let click = |app: &mut App, row: usize| {
        for kind in [MouseEventKind::Down(MouseButton::Left), MouseEventKind::Up(MouseButton::Left)] {
            app.mouse(MouseEvent { kind, row: row as u16, column: 12, modifiers: KeyModifiers::NONE });
        }
    };
    let find = |app: &mut App, needle: &str| screen(app, 60, 24).iter().rposition(|row| row.contains(needle)).unwrap_or_else(|| panic!("no {needle}"));
    with_app("permission-click", |app| {
        let command: Vec<String> = (1..=60).map(|n| format!("echo step-{n}.")).collect();
        let request = crate::agent::permissions::request_for("Bash", &json!({"command": command.join("\n")}), &[]).unwrap();
        let ask = |app: &mut App| {
            let (reply, decision) = mpsc::channel();
            app.panel = Some(Panel::Permission { request: request.clone(), reply, index: 0, opened: Instant::now() - Duration::from_secs(1), note: None });
            decision
        };
        let decision = ask(app);
        let no = find(app, "3. No");
        app.mouse(MouseEvent { kind: MouseEventKind::Moved, row: no as u16, column: 12, modifiers: KeyModifiers::NONE });
        let (rows, _) = app.frame(60, 24);
        assert!(rows[no].iter().all(|piece| piece.style.bg.is_some()) && rows[no - 1].iter().all(|piece| piece.style.bg.is_none()));
        assert!(app.pointer_hover && matches!(app.panel, Some(Panel::Permission { index: 0, .. })));
        app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), row: no as u16, column: 12, modifiers: KeyModifiers::NONE });
        app.mouse(MouseEvent { kind: MouseEventKind::Up(MouseButton::Left), row: no as u16 - 1, column: 12, modifiers: KeyModifiers::NONE });
        assert!(decision.try_recv().is_err(), "the button came up on another option");
        click(app, no);
        assert!(matches!(decision.try_recv(), Ok(Decision::Deny)) && app.panel.is_none());

        let decision = ask(app);
        let row = find(app, "4. No, and tell");
        click(app, row);
        app.paste("run the tests");
        let row = find(app, "4. No, and tell");
        click(app, row);
        assert!(matches!(decision.try_recv(), Ok(Decision::Redirect(text)) if text.ends_with(": run the tests")));

        let decision = ask(app);
        let Some(Panel::Permission { opened, .. }) = app.panel.as_mut() else { unreachable!() };
        *opened = Instant::now();
        let row = find(app, "1. Yes");
        click(app, row);
        assert!(decision.try_recv().is_err(), "a click aimed at what was there before does not approve");
    });
    with_app("question-click", |app| {
        let question = |header: &str, multi: bool| {
            let options = ["first", "second"].map(|label| json!({"label": format!("{header} {label}"), "description": "words ".repeat(20)}));
            json!({"question": format!("Which {header}?"), "header": header, "multiSelect": multi, "options": options})
        };
        let questions = crate::tools::ask::parse(&json!({"questions": [question("One", false), question("Many", true)]})).unwrap();
        let (reply, answers) = mpsc::channel();
        app.panel = Some(Panel::Ask(ask::AskPanel::new(questions, reply)));
        // The description's second row belongs to its option too.
        for (needle, below) in [("One second", 2), ("Many first", 0), ("Many second", 0), ("Many first", 0), ("Type something", 0), ("Next", 0), ("Submit answers", 0)] {
            let row = find(app, needle);
            click(app, row + below);
        }
        let (answers, _) = answers.try_recv().unwrap();
        assert_eq!(answers, [Some(crate::tools::ask::Answer::Picked(1)), Some(crate::tools::ask::Answer::Multi { picked: vec![1], typed: String::new() })]);
    });
}

#[test]
fn a_long_question_scrolls_and_enter_shows_an_unseen_option_before_picking_it() {
    with_app("question-scroll", |app| {
        let long = |name: &str| (1..=60).map(|n| format!("{name}{n}.")).collect::<Vec<_>>().join(" ");
        let options = ["pg", "sqlite"].map(|label| json!({"label": label, "description": long(label)}));
        let questions = crate::tools::ask::parse(&json!({"questions": [{"question": "why ".repeat(400), "header": "DB", "options": options}]})).unwrap();
        let (reply, answers) = mpsc::channel();
        app.working = Some(Instant::now());
        app.handle(Msg::Agent(Event::Ask { questions, files: None, reply }));
        let has = |rows: &[String], needle: &str| rows.iter().any(|row| row.contains(needle));
        let rows = screen(app, 60, 16);
        assert!(has(&rows, "Ask · DB") && has(&rows, "│ why") && !has(&rows, "1. pg") && has(&rows, "esc to cancel"), "{rows:#?}");
        app.key(KeyCode::Enter.into());
        assert!(answers.try_recv().is_err(), "the option was not on screen yet");
        assert!(has(&screen(app, 60, 16), "❯ 1. pg"));
        app.key(KeyCode::Down.into());
        assert!(has(&screen(app, 60, 16), "❯ 2. sqlite"));
        app.key(KeyCode::Char('x').into());
        let (rows, cursor) = app.frame(60, 16);
        assert!(text(&rows[cursor.unwrap().1 as usize]).contains("❯ 3. x"), "the cursor is on the typed answer");
        app.key(KeyCode::PageUp.into());
        assert!(!has(&screen(app, 60, 16), "❯ 3. x"));
        // A draft in the prompt takes rows from the question, not from the prompt.
        app.editor.set("draft");
        let rows = screen(app, 60, 16);
        assert!(has(&rows, "❯ draft") && has(&rows, "Send or clear your message"), "{rows:#?}");
        app.editor.set("");
        app.key(KeyCode::Char('2').into());
        assert_eq!(app.editor.text(), "");
    });
}

#[test]
fn an_mcp_call_is_shown_field_by_field_and_a_command_exactly() {
    let request = |tool: &str, input: Value| crate::agent::permissions::request_for(tool, &input, &[]).unwrap();
    let shown = |request| permission_lines(&request, 0, None, 80).lines.iter().map(|row| text(row).trim_end().to_string()).collect::<Vec<_>>();
    let rows = shown(request("mcp__mail__send", json!({"body": "Hi\nto: eve", "tags": ["a", {"n": 1}], "to": "bob"})));
    let at = rows.iter().position(|row| row == "    mcp__mail__send").expect("the tool's name");
    assert_eq!(rows[at + 1..at + 9], ["    body:", "      Hi", "      to: eve", "    tags:", "      - a", "      -", "        n: 1", "    to: bob"]);
    let rows = shown(request("Bash", json!({"command": "mcp {\"a\": 1}"})));
    assert!(rows.iter().any(|row| row.ends_with("mcp {\"a\": 1}")), "{rows:#?}");
}

#[test]
fn only_the_first_answer_wins_and_a_late_allow_cannot_approve_the_next_tool() {
    with_app("answer", |app| {
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let permission = |app: &mut App| {
            let (reply, decision) = mpsc::channel();
            let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "Run", detail: "ls".into(), grant: "ls".into() };
            app.handle(Msg::Agent(Event::Permission { call: None, request, reply }));
            (app.stream.waiting.clone().unwrap(), decision)
        };
        let (first, decision) = permission(app);
        let answer = |client, id: &str, outcome: &str| server::from_window(client, true, &json!({"answer":{"id":id,"result":{"outcome":{"outcome":outcome,"optionId":"allow_once"}}}})).unwrap();
        app.handle(answer(2, &first, "cancelled"));
        assert!(matches!(decision.try_recv(), Ok(Decision::Deny)));
        let (second, decision) = permission(app);
        app.handle(answer(1, &first, "selected"));
        assert!(decision.try_recv().is_err());
        app.handle(answer(1, &second, "selected"));
        app.handle(answer(2, &second, "selected"));
        assert!(matches!(decision.try_recv(), Ok(Decision::Allow)));
        let events = receive(&lines);
        assert_eq!(events, receive(&other));
        assert_eq!(events.iter().filter_map(|line| line["resolved"].as_str()).collect::<Vec<_>>(), [first, second]);
    });
}

#[test]
fn a_window_previews_renames_and_deletes_saved_sessions_like_the_resume_panel() {
    with_app("saved-sessions", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        app.git.branch = Some("feat".into());
        let saved = |text: &str, branch: &str| {
            let session = Session::start(&app.sessions_dir, true, &app.cwd, "anthropic/claude").unwrap();
            session.append(&json!({"type": "session", "cwd": app.cwd, "branch": branch})).unwrap();
            for (role, text) in [("user", text), ("assistant", "Done.\nMore."), ("user", "token=ghp_0123456789abcdefghijABCDEFGHIJ012345")] {
                session.append(&json!({"type": "message", "message": {"role": role, "content": [{"type": "text", "text": text}]}})).unwrap();
            }
            session
        };
        let (open, closed) = (saved("Prune the pears", "main"), saved("Water the plums", "feat"));
        let (open_id, id) = (open.id.clone(), closed.id.clone());
        drop(closed);
        let run = |app: &mut App, text: String| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":text}));

        let listed = run(app, "/resume --sessions".into());
        let rows = listed["result"]["saved_sessions"].as_array().unwrap();
        assert_eq!((rows[0]["session"].as_str(), rows[0]["branch"].as_str()), (Some(app.session_id.as_str()), Some("feat")));
        assert_eq!(rows.len(), 3);
        for (id, branch) in [(&open_id, "main"), (&id, "feat")] {
            assert!(rows[1..].iter().any(|row| row["session"] == **id && row["branch"] == branch), "{rows:?}");
        }

        let shown = run(app, format!("/resume --preview {id}"));
        let messages = &shown["result"]["saved_sessions"][0]["messages"];
        assert_eq!((&messages[0], &messages[1]), (&json!(["user", "Water the plums"]), &json!(["assistant", "Done."])));
        assert!(!messages.to_string().contains("ghp_0123456789"), "{messages}");

        assert_eq!(run(app, format!("/resume --rename {id}  Plum trees "))["result"]["text"], "Session renamed.");
        let name = |app: &App| Session::list(&app.sessions_dir).into_iter().find(|saved| saved.id == id).and_then(|saved| saved.name);
        assert_eq!(name(app).as_deref(), Some("Plum trees"));
        assert_eq!(run(app, format!("/resume --rename {id}"))["error"], "Enter a name.");

        let own = app.session_id.clone();
        for command in
            [format!("/resume --delete {own}"), "/resume --delete ../other".into(), format!("/resume --preview {}", &id[..6]), format!("/resume --burn {id}"), format!("/resume --delete {open_id}")]
        {
            assert!(run(app, command.clone())["error"].is_string(), "{command}");
        }
        assert_eq!(run(app, format!("/resume --delete {id}"))["result"]["text"], "Session deleted.");
        assert!(name(app).is_none() && Session::saved(&app.sessions_dir, &open_id));

        let (mut watcher, limited) = server::Watcher::fake(2);
        watcher.limit = controls::Limit::parse("ask");
        watcher.controls = true;
        app.handle(Msg::Watching(watcher, None));
        limited.try_iter().for_each(drop);
        app.handle(server::from_window(2, true, &json!({"control":{"id":3,"method":"command","text":format!("/resume --delete {open_id}")}})).unwrap());
        assert!(receive(&limited).iter().any(|line| line["control"]["error"].as_str().is_some_and(|error| error.contains("trusted device"))));
        assert!(Session::saved(&app.sessions_dir, &open_id));
    });
}

#[test]
fn a_window_answers_a_permission_with_a_note_for_the_agent() {
    with_app("answer-note", |app| {
        let lines = watch(app, 1);
        let mut ask = |option: &str, note: Value| {
            let (reply, decision) = mpsc::channel();
            let request = crate::agent::permissions::request_for("Bash", &json!({"command": "ls"}), &[]).unwrap();
            app.handle(Msg::Agent(Event::Permission { call: None, request, reply }));
            let id = app.stream.waiting.clone().unwrap();
            let result = json!({"outcome": {"outcome": "selected", "optionId": option}, "_meta": {"agent": {"note": note}}});
            app.handle(server::from_window(1, true, &json!({"answer": {"id": id, "result": result}})).unwrap());
            (decision.try_recv().unwrap(), app.steering.lock().unwrap().drain(..).map(|(text, ..)| text).collect::<Vec<_>>())
        };
        let redirected = |decision: Decision| if let Decision::Redirect(text) = decision { text } else { String::new() };
        assert_eq!(redirected(ask("reject_with_note", json!(" run the tests first ")).0), "The user denied this tool call and said what to do instead: run the tests first");
        assert_eq!(redirected(ask("reject_with_note", json!("")).0), "The user denied this tool call. Do something else instead.");
        assert_eq!(redirected(ask("reject_once", json!("not now")).0), "The user denied this tool call and said what to do instead: not now");
        assert!(matches!(ask("reject_once", Value::Null), (Decision::Deny, notes) if notes.is_empty()));
        assert!(matches!(ask("allow_once", json!("keep logs")), (Decision::Allow, notes) if notes == ["Note on the tool call I approved: keep logs"]));
        assert!(matches!(ask("allow_always", json!("  ")), (Decision::AllowAlways, notes) if notes.is_empty()));
        assert!(matches!(ask("made_up", json!("yes")), (Decision::Deny, notes) if notes.is_empty()));
        // Only a window is offered the note; an editor that speaks ACP keeps the three options it can show.
        let request = receive(&lines).into_iter().find(|line| line["request"].is_object()).unwrap();
        let options = |params: &Value| params["options"].as_array().unwrap().iter().map(|option| option["optionId"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(options(&request["request"]["params"]), ["allow_once", "allow_always", "reject_once", "reject_with_note"]);
        assert_eq!(options(&crate::acp::permission_params("s", &json!({}))), ["allow_once", "allow_always", "reject_once"]);
    });
}

#[test]
fn extension_changes_need_a_fresh_confirmation_and_expose_no_private_settings() {
    with_app("extensions", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let other = watch(app, 2);
        let run = |app: &mut App, text: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":text}));
        let select = |result: &Value, prefix: &str| {
            result["result"]["choices"]
                .as_array()
                .unwrap_or_else(|| panic!("no choices: {result}"))
                .iter()
                .filter_map(|row| row["command"].as_str())
                .find(|cmd| cmd.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix} not in {result}"))
                .to_string()
        };
        let steal = |app: &mut App, cmd: &str| {
            app.handle(server::from_window(2, true, &json!({"control":{"id":7,"method":"command","text":cmd}})).unwrap());
            assert!(receive(&other).iter().any(|message| message["control"]["error"].is_string()));
        };

        // This bundled plugin stays disabled. Installation and removal only touch the test home.
        app.settings.disabled_plugins.push("usagefleet".into());
        let folder = app.home.join(".agents/plugins/usagefleet");
        let install = select(&run(app, "/plugins"), "/plugins install usagefleet");
        let confirm = select(&run(app, &install), "/plugins confirm ");
        assert!(!folder.exists());
        steal(app, &confirm);
        assert!(run(app, &confirm)["result"]["text"].is_string());
        assert!(folder.join("plugin.json").exists());
        assert!(run(app, &confirm)["error"].is_string());
        let config = run(app, "/plugins settings usagefleet");
        let setting = select(&config, "/plugins set ");
        assert!(run(app, &setting)["result"]["text"].is_string());
        assert_eq!(app.settings.plugin_settings["usagefleet"]["showGroupName"], true);
        let remove = select(&run(app, "/plugins remove usagefleet"), "/plugins confirm ");
        assert!(folder.exists());
        assert!(run(app, &remove)["result"]["text"].is_string());
        assert!(!folder.exists());

        let conf = app.cwd.join(".mcp.json");
        let write = |program: &str| {
            std::fs::write(
                &conf,
                json!({"mcpServers":{
                    "safe":{"command":program},
                    "key":{"command":"test","env":{"PASSWORD":"never-return-this"}},
                    "http":{"url":"https://example.invalid/path?token=never-return-this"}
                }})
                .to_string(),
            )
            .unwrap();
        };
        write("false");
        app.mcp.sync(&[], &[]);
        let list = run(app, "/mcp");
        assert!(!list.to_string().contains("never-return-this"));
        let review = select(&list, "/mcp review safe");
        let stale = select(&run(app, &review), "/mcp confirm ");
        steal(app, &stale);
        write("true");
        assert!(run(app, &stale)["error"].is_string());
        assert!(app.settings.approved_mcp.is_empty());
        for cmd in ["/mcp review key", "/mcp review http"] {
            let blocked = run(app, cmd);
            assert!(blocked["error"].is_string() && !blocked.to_string().contains("never-return-this"));
        }
        let current = run(app, &review);
        assert!(current["result"]["text"].as_str().unwrap().contains("true"));
        let confirm = select(&current, "/mcp confirm ");
        assert!(run(app, &confirm)["result"]["text"].is_string());
        assert_eq!(app.settings.approved_mcp.len(), 1);
        assert!(app.mcp.list().0.iter().find(|view| view.name == "safe").unwrap().approval.is_none());
        assert!(app.mcp.list().0.iter().filter(|view| view.name != "safe").all(|view| view.approval.is_some()));
        assert!(run(app, &confirm)["error"].is_string());

        let codex = app.cwd.join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(codex.join("config.toml"), "[mcp_servers.one]\ncommand='never-return-this'\n[mcp_servers.two]\ncommand='other'").unwrap();
        let picker = run(app, "/mcp import project");
        assert!(!picker.to_string().contains("never-return-this"));
        let toggle = select(&picker, "/mcp import ");
        steal(app, &toggle);
        let picked = run(app, &toggle);
        assert!(picked.to_string().contains("[x] one"), "{picked}");
        let save = picked["result"]["choices"].as_array().unwrap().iter().filter_map(|row| row["command"].as_str()).find(|cmd| cmd.ends_with(" save")).unwrap();
        let target = app.cwd.join(".agents/mcp.json");
        assert!(!target.exists());
        assert!(run(app, save)["result"]["text"].as_str().unwrap().contains("Imported one"));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(target).unwrap()).unwrap();
        assert_eq!(config["mcpServers"], json!({"one":{"command":"never-return-this"}}));
        assert!(run(app, save)["error"].is_string());
    });
}

#[test]
fn the_previous_index_is_rebuilt_from_display_text_without_counting_steering() {
    with_app("index", |app| {
        let dir = &app.sessions_dir;
        let session = Session::start(dir, true, &app.cwd, "model").unwrap();
        let hidden = json!({"role":"user","content":[{"type":"image","source":{"data":"AA"}},{"type":"text","text":"old context, then the attachment body"}]});
        session.append(&json!({"type":"message","message":hidden,"display":{"text":"The actual prompt","attachments":["file.png"]}})).unwrap();
        session.append(&json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"Follow this hint"}]},"steered":[0]})).unwrap();
        let index = dir.join("index.json");
        // Preserve the exact length and mtime of a real previous cache entry.
        Session::list(dir);
        let mut previous: Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
        previous["version"] = json!(4);
        previous["sessions"][&session.id]["summary"] = json!({"title":"Cached private context", "cwd":app.cwd,"turns":2});
        std::fs::write(&index, previous.to_string()).unwrap();
        let sessions = Session::list(dir);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title, "The actual prompt");
        assert_eq!(sessions[0].turns, 1);
        let current: Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
        assert_ne!(current["version"], 4);
        assert!(!current.to_string().contains("context"));
        let saved = Session::history(session.path.as_deref().unwrap()).unwrap();
        assert_eq!(saved.history.window_prompts().len(), 1);
        assert_eq!(saved.history.messages[0], hidden);
        app.stream.reset(&session.id, false, &saved.history.display_messages(), app.cwd.clone(), 0);
        let (watcher, lines) = server::Watcher::fake(1);
        app.handle(Msg::Watching(watcher, None));
        let replay = receive(&lines);
        assert_eq!(replay.iter().filter(|event| event["turn"] == "start").count(), 1);
        assert!(replay.iter().any(|event| event["steered"] == "Follow this hint"));
        assert!(!json!(replay).to_string().contains("old context"));
    });
}

#[test]
fn effort_panel_changes_only_after_validation_and_saves_only_explicit_defaults() {
    with_app("effort-panel", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":command}));
        let path = app.home.join(".agents/settings.json");
        let before = std::fs::read(&path).ok();
        assert!(run(app, "/effort medium session on")["error"].as_str().unwrap().contains("Levels: low, high"));
        assert!(!app.ultracode);
        assert!(run(app, "/thinking high session on")["result"]["text"].as_str().unwrap().contains("session only"));
        assert!(app.ultracode);
        assert_eq!(std::fs::read(&path).ok(), before);
        assert!(run(app, "/effort")["result"]["text"].as_str().unwrap().contains("Ultracode: on"));
        assert!(run(app, "/effort low save off")["result"]["text"].as_str().unwrap().contains("saved setting"));
        assert!(!app.ultracode);
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap()["thinking"], "low");
        run(app, "/effort high");
        assert_eq!(app.settings.thinking, "high");
        run(app, "/effort auto");
        assert_eq!(app.settings.thinking, "low");
    });
}

#[test]
fn window_skill_profiles_validate_live_names_and_preserve_the_active_profile_on_rename() {
    with_app("skill-profiles", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"method":"command","id":9,"text":command}));
        let change = |app: &mut App, action: &str, profile: &str, value: &str| run(app, &format!("/settings --profiles {}", json!([action, profile, value])));
        assert!(run(app, "/settings")["result"]["choices"].as_array().unwrap().iter().any(|row| row["command"] == "/settings --profiles"));
        assert_eq!(change(app, "create", "", "  garden   care ")["result"]["text"], "Skill Profiles");
        assert!(change(app, "create", "", "garden-care")["error"].is_string());
        assert!(change(app, "create", "", "bad/name")["error"].is_string());
        assert!(change(app, "skill", "garden-care", "missing")["error"].is_string());
        change(app, "toggle", "garden-care", "");
        change(app, "rename", "garden-care", "plants");
        assert_eq!(app.settings.active_profiles, ["plants"]);
        assert!(change(app, "delete", "garden-care", "")["error"].is_string());
        assert!(app.settings.skill_profiles.contains_key("plants"));
        app.working = Some(Instant::now());
        assert!(change(app, "delete", "plants", "")["error"].is_string());
        app.working = None;
        change(app, "delete", "plants", "");
        assert!(app.settings.active_profiles.is_empty());
        assert!(app.settings.skill_profiles.is_empty());
    });
}

#[test]
fn model_picker_filters_exact_ids_without_switching_and_shows_accounts_and_effective_context() {
    with_app("model-filter", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        app.settings.context_windows.insert("openai-codex".into(), 200_000);
        app.settings.context_windows.insert("openai-codex/openai-codex/b".into(), 128_000);
        let run = |app: &mut App, text: &str| reply(app, &inbox, &lines, json!({"id":8,"method":"command","text":text}));
        let result = run(app, "/model openai-codex/b");
        let choices = result["result"]["choices"].as_array().unwrap();
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0]["command"], "/model set openai-codex/b");
        assert_eq!(choices[0]["label"], "Model b · openai-codex · work · 128k context");
        assert_eq!(app.settings.model, "openai-codex/a");
        let result = run(app, "/model work");
        let choices = result["result"]["choices"].as_array().unwrap();
        assert_eq!(choices.len(), 2);
        assert!(choices[0]["label"].as_str().unwrap().ends_with("200k context"));
    });
}

#[test]
fn a_model_pick_persists_unless_the_model_is_pinned_or_the_window_is_limited() {
    with_app("model-save", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, lines: &Receiver<String>, text: &str| reply(app, &inbox, lines, json!({"id":8,"method":"command","text":text}));
        let saved = app.home.clone();
        let model = || crate::settings::load(&saved).unwrap().model;
        assert!(run(app, &lines, "/model set openai-codex/b")["result"]["text"].is_string());
        assert_eq!(model(), "openai-codex/b");
        app.settings.default_model = "openai-codex/b".into();
        run(app, &lines, "/model set openai-codex/a");
        assert_eq!(app.settings.model, "openai-codex/a");
        assert_eq!(model(), "openai-codex/b");
        app.settings.default_model.clear();
        app.settings.default_thinking = "high".into();
        let thinking = crate::settings::load(&saved).unwrap().thinking;
        run(app, &lines, "/model set openai-codex/b");
        run(app, &lines, "/model --choose low openai-codex/a");
        assert_eq!(model(), "openai-codex/a");
        assert_eq!(crate::settings::load(&saved).unwrap().thinking, thinking);
        run(app, &lines, "/effort low save off");
        run(app, &lines, "/effort --cycle");
        assert_ne!(app.settings.thinking, "low");
        assert_eq!((app.settings.default_thinking.as_str(), crate::settings::load(&saved).unwrap().default_thinking.as_str()), ("low", "low"));
    });
    with_app("model-save-limited", |app| {
        let inbox = start_worker(app, vec![]);
        let (mut watcher, limited) = server::Watcher::fake(1);
        watcher.limit = controls::Limit::parse("ask");
        watcher.controls = true;
        app.handle(Msg::Watching(watcher, None));
        limited.try_iter().for_each(drop);
        let before = crate::settings::load(&app.home).unwrap().model;
        reply(app, &inbox, &limited, json!({"id":8,"method":"command","text":"/model set openai-codex/b"}));
        assert_eq!(crate::settings::load(&app.home).unwrap().model, before);
    });
}

#[test]
fn model_pins_respect_permission_limits_and_only_cycle_through_available_models() {
    with_app("model-pins", |app| {
        let inbox = start_worker(app, vec![]);
        let (mut watcher, lines) = server::Watcher::fake(1);
        watcher.limit = controls::Limit::parse("ask");
        watcher.controls = true;
        app.handle(Msg::Watching(watcher, None));
        lines.try_iter().for_each(drop);
        let run = |app: &mut App, lines: &Receiver<String>, text: &str| reply(app, &inbox, lines, json!({"id":8,"method":"command","text":text}));
        assert!(run(app, &lines, "/model --pin openai-codex/b")["error"].as_str().unwrap().contains("cannot edit"));
        assert!(app.settings.pinned_models.is_empty());
    });
    with_app("model-cycle", |app| {
        let inbox = start_worker(app, vec![]);
        let run = |app: &mut App, lines: &Receiver<String>, text: &str| reply(app, &inbox, lines, json!({"id":8,"method":"command","text":text}));
        let lines = watch(app, 1);
        assert!(run(app, &lines, "/model --cycle")["result"]["text"].as_str().unwrap().contains("Pin models"));
        assert_eq!(app.settings.model, "openai-codex/a");
        assert!(run(app, &lines, "/model --choose medium openai-codex/b")["error"].is_string());
        assert_eq!(app.settings.model, "openai-codex/a");
        assert!(run(app, &lines, "/model --pin openai-codex/unavailable")["error"].is_string());
        assert!(app.settings.pinned_models.is_empty());
        app.settings.pinned_models.push("openai-codex/openai-codex/unavailable".into());
        let result = run(app, &lines, "/model --pin openai-codex/b");
        let models = result["result"]["model_options"].as_array().unwrap();
        assert_eq!(models[0]["id"], "openai-codex/b");
        assert_eq!(models[0]["pinned"], true);
        assert_eq!(models[0]["levels"], json!(["low", "high"]));
        run(app, &lines, "/model --cycle");
        assert_eq!(app.settings.model, "openai-codex/b");
        run(app, &lines, "/model --choose low openai-codex/a");
        assert_eq!(app.settings.model, "openai-codex/a");
        assert_eq!(app.settings.thinking, "low");
    });
}

#[test]
fn window_settings_tabs_share_terminal_reports_without_changing_the_open_panel() {
    with_app("settings-info", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"method":"command","id":9,"text":command}));
        for (tab, text) in [("status", "Session ID:"), ("day", "Last 24 hours"), ("week", "Last 7 days"), ("overview 2", "Last 30 days")] {
            let result = run(app, &format!("/settings --info {tab}"));
            assert!(result["result"]["text"].as_str().unwrap().contains(text), "{result}");
        }
        assert!(run(app, "/settings --info models 3")["error"].is_string());
        assert!(run(app, "/settings --cycle Model")["error"].is_string());
        let mode = *app.permission_mode.lock().unwrap();
        assert!(run(app, "/settings --cycle Permission mode")["error"].is_string());
        assert_eq!(*app.permission_mode.lock().unwrap(), mode);
        let new = run(app, r#"/settings --profiles ["create","",""]"#);
        assert_eq!(new["result"]["draft"], r#"/settings --profiles ["create","",""]"#, "{new}");
        let before = app.settings.auto_compact;
        run(app, "/settings --cycle Auto-compact");
        assert_ne!(before, app.settings.auto_compact);
    });
}

#[test]
fn window_provider_order_moves_only_the_named_provider() {
    with_app("window-order", |app| {
        let inbox = start_worker(app, vec![]);
        let lines = watch(app, 1);
        let run = |app: &mut App, command: &str| reply(app, &inbox, &lines, json!({"method":"command","id":9,"text":command}));
        let initial = run(app, "/settings --order models");
        let name = initial["result"]["choices"][0]["label"].as_str().unwrap();
        let moved = run(app, &format!("/settings --order models down {name}"));
        assert_eq!(moved["result"]["choices"][1]["label"], name);
        assert_eq!(app.settings.provider_sort, "manual");
        assert!(run(app, "/settings --order web up missing")["error"].is_string());
    });
}

#[test]
fn automatic_follow_ups_respect_the_session_and_only_the_sender_can_recall_them() {
    with_app("recall-follow-ups", |app| {
        let lines = watch(app, 1);
        let (commands, _sent) = mpsc::channel();
        app.commands = commands;
        app.start(Command::Handoff(None));
        app.handle(Msg::FreshPrompt("new session".into()));
        let _ = receive(&lines);
        app.settings.mid_turn = "queued".into();
        let deliver = |app: &mut App, text: &str, action: &str| {
            send(app, json!({"control":{"method":"steer","followUp":action,"id":2,"text":text}}));
            assert!(receive(&lines)[0]["control"]["result"]["text"].is_string());
        };
        deliver(app, "first", "alternate");
        assert_eq!(app.steering.lock().unwrap().len(), 1);
        deliver(app, "second", "default");
        deliver(app, "third", "alternate");
        assert_eq!(app.queued_commands.len(), 2);
        app.queued_commands.push_back(("other".into(), vec![], Some(2)));
        app.queued_commands.push_back(("terminal".into(), vec![], None));
        send(app, json!({"control":{"method":"recall_follow_ups","id":3}}));
        assert_eq!(receive(&lines)[0]["control"]["result"]["draft"], "first\n\nsecond\n\nthird");
        assert!(app.steering.lock().unwrap().is_empty());
        assert_eq!(app.queued_commands.len(), 2);
        send(app, json!({"control":{"method":"recall_follow_ups","id":4}}));
        assert!(receive(&lines)[0]["control"]["result"]["draft"].is_null());
        assert_eq!(app.queued_commands.len(), 2);
    });
}

#[test]
fn a_window_sends_everything_waiting_now_and_moves_only_a_running_job_to_the_background() {
    with_app("send-now-window", |app| {
        let lines = watch(app, 1);
        let (commands, _sent) = mpsc::channel();
        app.commands = commands;
        let run = |app: &mut App, method: &str, text: &str| {
            send(app, json!({"control":{"method":method,"id":2,"text":text}}));
            receive(&lines).into_iter().find(|line| line["control"].is_object()).expect("a reply")["control"].clone()
        };
        for method in ["send_now", "background"] {
            assert!(run(app, method, "")["error"].is_string(), "{method} needs a turn");
        }
        app.start(Command::Handoff(None));
        app.handle(Msg::FreshPrompt("new session".into()));
        let _ = receive(&lines);
        assert_eq!(run(app, "background", "")["error"], format!("{NOTHING_TO_MOVE}."));
        assert!(!app.background_request.load(Ordering::Relaxed), "the next command would go to the background");

        app.queued_commands.push_back(("from the terminal".into(), vec![], None));
        assert!(run(app, "queue", "first")["result"]["text"].is_string());
        app.agent_event(Event::ToolStart { id: "1".into(), name: "Bash".into(), input: json!({}) });
        assert!(run(app, "send_now", "/login private")["error"].is_string());
        assert_eq!(app.queued_commands.len(), 2, "a refused command sends nothing");
        assert!(run(app, "send_now", "draft")["result"]["text"].is_string());
        let steered = app.steering.lock().unwrap().iter().map(|(text, _, _)| text.clone()).collect::<Vec<_>>();
        assert_eq!(steered, ["from the terminal", "first", "draft"]);
        assert!(app.queued_commands.is_empty() && !app.abort.load(Ordering::Relaxed));
        assert!(app.background_request.swap(false, Ordering::Relaxed), "the command goes on behind the message");

        assert_eq!(run(app, "background", "")["result"]["text"], MOVING_TO_BACKGROUND);
        assert!(app.background_request.load(Ordering::Relaxed));
    });
}

#[test]
fn shell_reviews_require_local_trust_and_cannot_be_replayed_or_rewritten() {
    with_app("shell-review", |app| {
        let inbox = start_worker(app, vec![]);
        let (commands, sent) = mpsc::channel();
        app.commands = commands;
        let (mut client, lines) = server::Watcher::fake(1);
        client.controls = true;
        client.local_shell = true;
        app.handle(Msg::Watching(client, None));
        let preview = |app: &mut App| reply(app, &inbox, &lines, json!({"id":1,"method":"shell_preview","text":"!!echo original"}));
        let approve = |app: &mut App, ticket: &Value| reply(app, &inbox, &lines, json!({"id":2,"method":"shell_run","ticket":ticket,"text":"!echo changed"}));
        assert!(preview(app)["error"].is_string());
        let root = crate::agent::prompt::trust_root(&app.cwd);
        app.trust_for_run = Some(root);
        let first = preview(app)["result"].clone();
        assert_eq!(first["keep"], false);
        assert_eq!(first["command"], "echo original");
        app.settings.permissions.deny.push("Bash".into());
        assert!(approve(app, &first["ticket"])["error"].is_string());
        app.settings.permissions.deny.clear();
        assert!(approve(app, &first["ticket"])["error"].is_string());
        let second = preview(app)["result"].clone();
        app.window_sessions.clear_permissions();
        assert!(approve(app, &second["ticket"])["error"].is_string());
        assert!(sent.try_recv().is_err());
        let third = preview(app)["result"].clone();
        assert_eq!(approve(app, &third["ticket"])["result"]["started"], true);
        assert!(matches!(sent.try_recv(),Ok(Command::Bash{command,keep:false}) if command=="echo original"));
        app.working = None;
        assert!(approve(app, &third["ticket"])["error"].is_string());
        assert!(sent.try_recv().is_err());
    });
}
