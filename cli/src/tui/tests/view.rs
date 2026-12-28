use super::*;

#[test]
fn plan_file_name_comes_from_the_first_heading() {
    assert_eq!(plan_file_name("intro\n# Add /plan export, v2!\n## Steps"), "ADD_PLAN_EXPORT_V2_PLAN.md");
    assert_eq!(plan_file_name("no heading"), "PLAN.md");
}

#[test]
fn a_narrow_permission_prompt_wraps_its_options_and_key_hints() {
    let request = Request { kind: Kind::Command, question: "Would you like to run the following command?", detail: "ls".into(), grant: "ls".into() };
    let rows: Vec<String> = permission_lines(&request, 1, None, 40).lines.iter().map(text).collect();
    assert!(rows.iter().all(|row| width(row) <= 40), "{rows:#?}");
    let always = rows.iter().position(|row| row.starts_with("  → 2. Yes, and don't")).expect("the selected option");
    assert!(rows[always + 1].starts_with("       ") && rows[always + 1].contains("exact"), "{rows:#?}");
    assert!(rows.iter().any(|row| row.contains("↑/↓ to navigate")) && rows.iter().any(|row| row.contains("esc to deny")), "{rows:#?}");
}

#[test]
fn welcome_header_draws_three_mascot_rows_within_width() {
    let home = std::env::temp_dir().join(format!("agent-welcome-header-{}", std::process::id()));
    let app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    for width in [80, 120, 36] {
        let rows = app.welcome_header(width);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| line_width(row) <= width), "{width}");
    }
    let wide: Vec<String> = app.welcome_header(80).iter().map(text).collect();
    assert!(wide[0].contains("agent v"), "{wide:?}");
}

#[test]
fn token_counter_counts_up_through_a_jump_and_drops_with_the_estimate() {
    let mut shown = 0;
    let mut frames = Vec::new();
    while shown < 10 {
        shown = count_toward(shown, 10);
        frames.push(shown);
    }
    assert_eq!(frames, [2, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(count_toward(500, 300), 300);
}

#[test]
fn duration_rolls_minutes_into_hours() {
    assert_eq!(duration(Duration::from_secs(59)), "59s");
    assert_eq!(duration(Duration::from_secs(27811)), "7h 43m 31s");
}

#[test]
fn transcript_points_count_up_from_the_last_line() {
    let layout = Layout { transcript_rows: 10, ..Layout::default() };
    assert_eq!(layout.transcript_point(0, 9, 3), Point { line: 0, column: 3 });
    assert_eq!(layout.transcript_point(0, 0, 3), Point { line: 9, column: 3 });
    assert_eq!(layout.transcript_point(4, 9, 3), Point { line: 4, column: 3 });
}

#[test]
fn a_subagent_on_another_computer_shows_its_task_not_its_session_file_path_there() {
    let shown = |run: crate::agent::subagent::Run| {
        run.state.lock().unwrap().session = Some("/nonexistent/agent-remote-session.jsonl".into());
        let mut view = RunView { run: Arc::new(run), loaded: None, built: None, lines: Vec::new() };
        view.lines(80, Path::new("/")).iter().map(text).collect::<Vec<_>>().join("\n")
    };
    assert!(shown(crate::agent::subagent::scan_run()).starts_with("✗"));
    assert_eq!(shown(crate::agent::subagent::scan_run_on("arturs-mac-studio")), "· task: scan");
}

#[test]
fn a_watched_subagent_is_not_rebuilt_on_every_append() {
    use std::io::Write as _;
    let dir = std::env::temp_dir().join(format!("agent-run-view-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let session = dir.join("abc123.jsonl");
    let append = |text: &str| {
        let entry = json!({"type": "message", "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}});
        writeln!(std::fs::OpenOptions::new().create(true).append(true).open(&session).unwrap(), "{entry}").unwrap();
    };
    let run = crate::agent::subagent::scan_run();
    run.state.lock().unwrap().session = Some(session.to_str().unwrap().into());
    let mut view = RunView { run: Arc::new(run), loaded: None, built: None, lines: Vec::new() };
    let shows = |view: &mut RunView, width: usize, text: &str| view.lines(width, Path::new("/")).iter().map(self::text).any(|line| line.contains(text));
    append("first");
    let first = shows(&mut view, 80, "first");
    append("second");
    let held = !shows(&mut view, 80, "second");
    view.built = Some(Instant::now() - Duration::from_secs(1));
    let after_the_cap = shows(&mut view, 80, "second");
    append("third");
    let at_a_new_width = shows(&mut view, 60, "third");
    append("fourth");
    view.run.state.lock().unwrap().result = Some(Ok("done".into()));
    let once_finished = shows(&mut view, 60, "fourth");
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!([first, held, after_the_cap, at_a_new_width, once_finished], [true; 5]);
}

#[test]
fn tasks_list_shells_and_agents_on_separate_tabs() {
    use crate::agent::subagent::{RunState, scan_run};
    let done = scan_run();
    *done.state.lock().unwrap() = RunState { elapsed: Some(Duration::from_secs(165)), result: Some(Ok("found".into())), usage: Usage { output: 11_000, ..Usage::default() }, ..Default::default() };
    let mut running = scan_run();
    (running.label, running.model, running.thinking) = ("recon 1a".into(), "claude-sonnet-5".into(), "medium".into());
    let sonnet = Model {
        provider: "anthropic".into(),
        id: "claude-sonnet-5".into(),
        name: "Claude Sonnet 5".into(),
        context_window: 1,
        max_tokens: 1,
        accounts: Vec::new(),
        price: None,
        async_tools: false,
        default_effort: None,
        efforts: Vec::new(),
    };
    let mut script = scan_run();
    (script.label, script.launch.script) = ("script".into(), true);
    let runs = [Arc::new(done), Arc::new(running), Arc::new(script)];
    let rows: Vec<String> = tasks_panel(&[], &runs, &[], &[], &[sonnet], TaskTab::Agents, 1, 80).iter().map(text).collect();
    assert_eq!(rows[1..3], ["  Background  Shells 0   Agents 3 ", "  2 active agents"]);
    assert_eq!(rows[4], "    ✓ scan       done · 0 tools · opus high");
    assert_eq!(rows[5], "  → ● recon 1a   running · 0 tools · sonnet 5 medium");
    assert_eq!(rows[6], "    ● script     running · 0 tools", "a script run has no model");
    assert_eq!(rows.last().unwrap(), "  ↑/↓ to select · tab to switch · enter to view · x to stop · esc to close");
    let shells: Vec<String> = tasks_panel(&[], &runs, &[], &[], &[], TaskTab::Shells, 0, 80).iter().map(text).collect();
    assert_eq!(shells[1], "  Background   Shells 0   Agents 3");
    assert_eq!(shells[4], "    No shells yet.");
    let peer = |session: &str, title: &str, busy| Peer {
        pid: 1,
        private: false,
        session: session.into(),
        title: title.into(),
        cwd: "/repo".into(),
        busy,
        started_by: "me".into(),
        first_session: String::new(),
        socket: PathBuf::new(),
    };
    let sessions = [peer("abc123", "review #320", true), peer("def456", "", false)];
    let started: Vec<String> = tasks_panel(&[], &runs, &sessions, &[], &[], TaskTab::Sessions, 0, 80).iter().map(text).collect();
    assert_eq!(started[1..3], ["  Background  Shells 0  Agents 3   Sessions 2 ", "  2 active agents · 1 working session"]);
    assert_eq!(started[4], "  → ● review #320   working · /repo");
    assert_eq!(started[5], "    ■ def456        idle · /repo", "an untitled session shows its id");
    assert_eq!(started.last().unwrap(), "  ↑/↓ to select · tab to switch · enter to view (/back returns) · x to stop · esc to close");
}

#[test]
fn background_line_shows_shells_agents_sessions_and_viewed_on_one_row() {
    let row = |shells, agents, viewed, focus| text(&background_line(shells, agents, 0, 0, viewed, focus));
    assert_eq!(row(2, 13, None, None), "  2 shells · 13 agents · ↓ to view");
    assert_eq!(row(0, 1, None, Some(0)), "  1 agent · Enter to view");
    assert_eq!(row(1, 0, Some("scan"), None), "  1 shell · ↓ to view · viewing scan · Esc back");
    assert_eq!(row(0, 0, Some("scan"), None), "  viewing scan · Esc back");
    assert!(row(0, 0, None, None).is_empty());
    assert_eq!(text(&background_line(0, 1, 4, 0, None, None)), "  1 agent · 4 sessions · ↓ to view");
    assert_eq!(text(&background_line(0, 0, 0, 2, None, None)), "  2 scheduled · ↓ to view");
    let focused = background_line(2, 13, 0, 0, None, Some(1));
    assert_eq!(focused[1].style, BG_PILL);
    assert_eq!(focused[3].style, Style::fg(16).on(45));
}

#[test]
fn short_path_cuts_every_folder_but_the_last() {
    assert_eq!(short_path("~/Developer/adescom/vapp-v2-frontend"), "~/Dev/ade/vapp-v2-frontend");
    assert_eq!(short_path("/private/tmp"), "/pri/tmp");
    assert_eq!(short_path("~"), "~");
    assert_eq!(short_path("~/Żółtość/x"), "~/Żół/x");
}

#[test]
fn prompt_box_renders_two_compact_lines_with_indicators_and_shortcuts() {
    let boxed = |left: &str, right: &str, width| {
        let left = if left.is_empty() { Vec::new() } else { vec![span(left, BG_PILL)] };
        let right = if right.is_empty() { Vec::new() } else { vec![span(right, MUTED)] };
        let lines = prompt_box(vec![vec![span("❯ hi", PLAIN)]], left, right, width);
        lines.iter().map(|line| text(line).trim_end().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(boxed("", "? for shortcuts", 24), ["❯ hi", "  ? for shortcuts"]);
    assert_eq!(boxed("  1 agent", "? shortcuts", 28), ["❯ hi", "  1 agent      ? shortcuts"]);
    assert_eq!(boxed("  2 shells · 1 agent", "? for shortcuts", 22), ["❯ hi", "  2 shells · 1 agent"]);
}

#[test]
fn star_fills_only_while_the_band_passes_it() {
    let lit = shimmer_line(WORKING, 3, "star");
    assert_eq!(text(&lit), " ✦ Working");
    assert_eq!(lit[1].style, Style::fg(255));

    let later = shimmer_line(WORKING, 10, "star");
    assert_eq!(text(&later), " ✧ Working");
    assert_eq!(later[1].style, DIM);
    assert_eq!(later[3 + 5].style, Style::fg(255));
}

#[test]
fn every_working_animation_but_the_star_moves_at_a_steady_width() {
    for animation in WORKING_ANIMATIONS.iter().filter(|name| **name != "star") {
        let lines: Vec<Line> = (0..40).map(|tick| shimmer_line(WORKING, tick, animation)).collect();
        assert!(lines.iter().all(|line| line_width(line) == line_width(&lines[0])), "{animation} changes width");
        assert!(lines.iter().any(|line| text(line) != text(&lines[0])), "{animation} never moves");
        assert!(line_width(&lines[0]) <= WORKING.len() + 9, "{animation} is too wide");
    }
    assert_eq!(text(&shimmer_line(WORKING, 0, "scanner")), " ■····· Working");
    assert_eq!(text(&shimmer_line(WORKING, 3, "scanner")), " ■■■··· Working");
    // 110 ms frames on an 80 ms tick: tick 7 is 560 ms in, the sixth frame.
    assert_eq!(text(&shimmer_line(WORKING, 7, "radar")), " ● Working");
}

#[test]
fn done_mark_flashes_bright_then_rests_gray() {
    assert_eq!((done_mark("radar", Duration::ZERO).text.as_str(), done_mark("radar", Duration::ZERO).style), ("◉", BRIGHT));
    assert_eq!((done_mark("radar", DONE_FLASH).text.as_str(), done_mark("radar", DONE_FLASH).style), ("●", MUTED));
    assert_eq!((done_mark("flower", Duration::ZERO).text.as_str(), done_mark("flower", Duration::ZERO).style), ("✽", CLAUDE_SHIMMER));
    assert_eq!((done_mark("flower", DONE_FLASH).text.as_str(), done_mark("flower", DONE_FLASH).style), ("✻", MUTED));
    assert_eq!((done_mark("star", Duration::ZERO).text.as_str(), done_mark("star", Duration::ZERO).style), ("✧", DIM));
}

#[test]
fn reduced_motion_rests_every_working_animation_beside_a_steady_label() {
    for animation in WORKING_ANIMATIONS {
        let line = still_line(WORKING, animation);
        assert_eq!(line[1], done_mark(animation, DONE_FLASH));
        assert_eq!((line.len(), line[3].style), (4, MUTED));
    }
    assert_eq!(text(&still_line(WORKING, "flower")), " ✻ Working…");
}

#[test]
fn ascii_glyphs_leave_no_symbol_in_an_animation_a_panel_or_a_cut_row() {
    let home = std::env::temp_dir().join(format!("agent-tui-ascii-{}", std::process::id()));
    let mut app = test_app(&home);
    app.settings.glyphs = "ascii".into();
    let pinned = Model { provider: "openai-codex".into(), id: "gpt-pear".into(), accounts: vec!["work".into()], context_window: 200_000, max_tokens: 8192, ..Model::default() };
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(std::slice::from_ref(&pinned))).unwrap();
    assert!(app.client.load_cached_catalog(&pinned.id));
    app.settings.pinned_models = vec![model_key(&pinned)];
    let screen = |app: &mut App, what: &str| {
        for width in [120, 48] {
            for row in app.frame(width, 60).0 {
                assert!(text(&row).is_ascii(), "{what}: {}", text(&row));
                assert!(line_width(&row) <= width, "{what}: {}", text(&row));
            }
        }
        app.frame(120, 60).0.iter().map(text).collect::<Vec<_>>().join("\n")
    };
    let first = screen(&mut app, "start");
    assert!(!first.is_empty());
    for animation in WORKING_ANIMATIONS {
        for tick in 0..40 {
            let row = text(&shimmer_line(WORKING, tick, animation));
            assert!(row.is_ascii(), "{animation}: {row}");
        }
        assert!([Duration::ZERO, DONE_FLASH].iter().all(|at| done_mark(animation, *at).text.is_ascii()), "{animation}");
    }
    for command in [
        "/settings",
        "/model",
        "/theme",
        "/permissions",
        "/memory",
        "/plugins",
        "/skills",
        "/mcp",
        "/usage",
        "/stats",
        "/history",
        "/help",
        "/hotkeys",
        "/status",
        "/context",
        "/thinking",
        "/voice settings",
    ] {
        app.submit(command.into(), false);
        let shown = screen(&mut app, command);
        match command {
            "/settings" => assert!(shown.contains(" >"), "{shown}"),
            "/model" => assert!(shown.contains(&format!("* {}", pinned.id)), "{shown}"),
            _ => {}
        }
        app.panel = None;
    }
    // A value loses its arrow in this mode too, or no typed value would match one.
    app.submit("/config unload_idle_sessions_after=off".into(), false);
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(app.settings.unload_idle_sessions_after_minutes, 0);
    assert!(text(&render::link_tooltip_line("https://a.dev/long/path", 12)).ends_with("..."));
    assert!(render::truncate(&vec![span("pears", PLAIN)], 2).iter().all(|part| part.text.is_ascii()));
    render::set_glyph_mode(false, false);
}

#[test]
fn reduced_motion_holds_the_frame_still_between_seconds_and_snaps_the_token_count() {
    let home = std::env::temp_dir().join(format!("agent-tui-still-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (client, _) = server::Client::fake(1);
    app.add_client(client);
    app.prompt_usage.output = 4000;
    let frames = |app: &mut App| -> Vec<Vec<Line>> {
        [0, 160, 240, 500]
            .map(|ms| {
                // Through a turn's first half second, a running tool and the flash of its done row.
                let at = Instant::now() - Duration::from_millis(ms);
                (app.working, app.turn_ended) = (Some(at), Some(at));
                app.entries.clear();
                app.push(Item::Tool { id: String::new(), name: "Bash".into(), input: json!({"command": "ls"}), result: None, progress: None, started: Some(at), calls: Vec::new() });
                app.push(Item::Done { took: Duration::from_secs(1), usage: Usage::default(), total: Duration::from_secs(1) });
                app.shown_output = 0;
                app.frame(80, 24).0
            })
            .to_vec()
    };
    app.settings.reduce_motion = "on".into();
    let still = frames(&mut app);
    assert!(still.iter().all(|frame| *frame == still[0]), "{still:?}");
    assert!(still[0].iter().any(|line| text(line).contains("✻ Working… (0s · ↓ 4k tokens)")), "{:?}", still[0]);
    app.settings.reduce_motion = "off".into();
    let moving = frames(&mut app);
    assert!(moving.iter().skip(1).all(|frame| *frame != moving[0]));
    assert!(!moving[0].iter().any(|line| text(line).contains("4k tokens")), "the count plays from 0");
}

#[test]
fn reduced_motion_wakes_a_working_session_once_a_second() {
    let home = std::env::temp_dir().join(format!("agent-tui-still-ticks-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    for id in [1, 2] {
        let (client, _) = server::Client::fake(id);
        app.add_client(client);
    }
    let started = Instant::now();
    app.working = Some(started);
    assert_eq!(app.next_frame(Instant::now()), ANIMATION_TICK);
    app.clients[1].reduce_motion = true;
    assert!(app.reduced_motion(), "one terminal is enough");
    // The next frame lands on the second the elapsed time changes at.
    let wait = app.next_frame(Instant::now());
    let left = Duration::from_secs(1) - Duration::from_nanos(started.elapsed().subsec_nanos().into());
    assert!(wait <= Duration::from_secs(1) && wait >= left, "{wait:?}, {left:?}");
    let tool = Instant::now() - Duration::from_millis(600);
    app.push(Item::Tool { id: String::new(), name: "Bash".into(), input: json!({"command": "ls"}), result: None, progress: None, started: Some(tool), calls: Vec::new() });
    assert!(app.next_frame(Instant::now()) <= Duration::from_millis(400) || tool.elapsed() > Duration::from_secs(1), "a tool's seconds count on their own");
    app.entries.clear();
    app.panel = Some(Panel::Effort { level: "max", ultracode: true, opened: started });
    app.transcribing = Some(started);
    assert!(app.next_frame(Instant::now()) > ANIMATION_TICK || started.elapsed() > Duration::from_millis(900));
    app.working = None;
    app.turn_ended = Some(Instant::now());
    assert_eq!(app.next_frame(Instant::now()), Duration::from_secs(1));
    app.hint = Some(("copied".into(), Instant::now() - HINT_LIFETIME));
    assert_eq!(app.next_frame(Instant::now()), Duration::from_millis(1), "a hint still leaves on time");
}

#[test]
fn reduced_motion_draws_again_at_once_when_a_second_passed_while_drawing() {
    let home = std::env::temp_dir().join(format!("agent-tui-still-late-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let (client, _) = server::Client::fake(1);
    app.add_client(client);
    app.settings.reduce_motion = "on".into();
    // The frame showed the tool's 0 seconds, and its first one passed before the wait began.
    let drawn = Instant::now() - Duration::from_millis(10);
    app.working = Some(drawn);
    let tool = drawn - Duration::from_millis(995);
    app.push(Item::Tool { id: String::new(), name: "Bash".into(), input: json!({"command": "ls"}), result: None, progress: None, started: Some(tool), calls: Vec::new() });
    assert_eq!(app.next_frame(drawn), Duration::ZERO);
}

#[test]
fn done_rows_follow_the_working_animation_setting() {
    let home = std::env::temp_dir().join(format!("agent-tui-done-mark-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.push(Item::Done { took: Duration::from_secs(83), usage: Usage::default(), total: Duration::from_secs(600) });
    let first = |app: &mut App| text(&app.transcript_tail(80, 1).0[0]);
    assert!(first(&mut app).starts_with("✻ Worked for 1m 23s"), "{}", first(&mut app));
    app.settings.working_animation = "diamond".into();
    assert!(first(&mut app).starts_with("◆ Worked for 1m 23s"), "{}", first(&mut app));
}

#[test]
fn working_label_says_thinking_only_before_the_answer_starts() {
    let assistant = |text: &str, thinking: &str| Item::Assistant { text: text.into(), thinking: thinking.into() };
    assert_eq!(working_label(Some(&assistant("", "hm"))), THINKING);
    assert_eq!(working_label(Some(&assistant("ok", "hm"))), WORKING);
    assert_eq!(working_label(Some(&assistant("", ""))), WORKING);
    assert_eq!(working_label(None), WORKING);
}

#[test]
fn recording_line_shows_minutes_and_seconds() {
    let line = recording_line(Duration::from_secs(75));
    assert_eq!(text(&line), " ● 1:15  Enter to transcribe · Esc to cancel");
    assert_eq!(line[0].style, ERROR);
}

#[test]
fn hotkeys_list_groups_with_keys_in_one_column() {
    let rows: Vec<String> = hotkeys_lines(&keybindings::Keymap::default()).iter().map(text).collect();
    assert_eq!(rows[0], "ℹ hotkeys");
    assert_eq!(rows[1], "  Send & Prompts");
    assert!(rows[2].starts_with("    !  "), "{rows:?}");
    let column = |row: &String| row.trim_start().len() - row.trim_start().split("  ").skip(1).collect::<Vec<_>>().join("  ").trim_start().len();
    let starts: Vec<usize> = rows.iter().filter(|row| row.starts_with("    ")).map(|row| row.len() - row.trim_start().len() + column(row)).collect();
    assert!(starts.windows(2).all(|pair| pair[0] == pair[1]), "{rows:?}");
}

#[test]
fn context_use_turns_yellow_at_70_and_red_at_90_percent() {
    assert_eq!([69, 70, 89, 90].map(context_style), [MUTED, WARN, WARN, ERROR]);
}

#[test]
fn token_counts_round_like_pi() {
    assert_eq!([tokens(950), tokens(14_400), tokens(999_600), tokens(1_250_000), tokens(3_140_000_000)], ["950", "14k", "1.0M", "1.2M", "3.1B"]);
}

#[test]
fn scrollbar_thumb_tracks_the_position_and_hides_when_everything_fits() {
    assert!(scrollbar(4, 4, 0).is_empty());
    assert_eq!(scrollbar(8, 4, 0), [" ", " ", "╷", "╵"]);
    assert_eq!(scrollbar(8, 4, 4), ["╷", "╵", " ", " "]);
    assert_eq!(scrollbar(100, 3, 48), [" ", "•", " "]);
}

#[test]
fn ascii_glyphs_draw_a_thicker_scrollbar_too() {
    assert_eq!((render::to_ascii_glyphs("╷│╵"), render::to_ascii_glyphs("▗▐▝")), ("|||".into(), "###".into()));
}

#[test]
fn a_scrollbar_thumb_dragged_to_a_row_is_drawn_there() {
    for visible in 2..30 {
        for total in visible + 1..300 {
            let room = visible - scrollbar_thumb(total, visible, 0).len();
            for top in 0..=room {
                let scroll = scroll_at_thumb(total, visible, top);
                assert_eq!(scrollbar_thumb(total, visible, scroll).start, top, "{visible} of {total}");
            }
            assert_eq!((scroll_at_thumb(total, visible, 0), scroll_at_thumb(total, visible, usize::MAX)), (total - visible, 0));
        }
    }
}

#[test]
fn pinned_prompt_keeps_three_rows_and_marks_the_cut() {
    let text = |rows: &[Line]| rows.iter().map(|row| row.iter().map(|s| s.text.as_str()).collect::<String>()).collect::<Vec<_>>();
    let mut rows = vec![vec![span("x", PLAIN)]; 5];
    pin_prompt(&mut rows, &render_item(&Item::User("a\nb".into()), 10, false, false, Path::new("/repo")), 10);
    assert_eq!(text(&rows), ["❯ a       ", "  b       ", "x", "x", "x"]);
    pin_prompt(&mut rows, &render_item(&Item::User("1\n2\n3\n4".into()), 10, false, false, Path::new("/repo")), 10);
    assert_eq!(text(&rows), ["❯ 1       ", "  2       ", "  3…      ", "x", "x"]);
    assert!(rows[2].iter().all(|s| s.style.bg == Some(PROMPT_BG)));
}

#[test]
fn subagent_lines_render_its_session_file() {
    let dir = std::env::temp_dir().join(format!("agent-subagent-lines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let session = dir.join("abc123.jsonl");
    let messages = [json!({"role": "user", "content": [{"type": "text", "text": "review auth"}]}), json!({"role": "assistant", "content": [{"type": "text", "text": "Token stays cached."}]})];
    let entries: Vec<String> = messages.iter().map(|message| json!({"type": "message", "message": message}).to_string()).collect();
    std::fs::write(&session, entries.join("\n") + "\n").unwrap();
    let lines = subagent_lines(&session, 60, Path::new("/repo"));
    std::fs::remove_dir_all(&dir).unwrap();
    let lines: Vec<String> = lines.unwrap().iter().map(text).collect();
    assert!(lines.iter().any(|line| line.contains("review auth")));
    assert!(lines.iter().any(|line| line.contains("Token stays cached.")));
}

#[test]
fn subagent_lines_show_each_tool_call_and_keep_tool_rows_together() {
    let dir = std::env::temp_dir().join(format!("agent-subagent-tools-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let session = dir.join("abc123.jsonl");
    let tool = |id: &str, path: &str| json!({"type": "tool_use", "id": id, "name": "Read", "input": {"file_path": path}});
    let result = |id: &str, failed: bool| json!({"type": "tool_result", "tool_use_id": id, "content": "ok", "is_error": failed});
    let messages = [
        json!({"role": "assistant", "content": [tool("a", "one.rs"), tool("b", "two.rs"), tool("c", "three.rs")]}),
        json!({"role": "user", "content": [result("a", false), result("b", false), result("c", true)]}),
        json!({"role": "assistant", "content": [{"type": "text", "text": "Done."}]}),
    ];
    let entries: Vec<String> = messages.iter().map(|message| json!({"type": "message", "message": message}).to_string()).collect();
    std::fs::write(&session, entries.join("\n") + "\n").unwrap();
    let lines = subagent_lines(&session, 60, Path::new("/repo"));
    std::fs::remove_dir_all(&dir).unwrap();
    let lines: Vec<String> = lines.unwrap().iter().map(text).collect();
    let first = lines.iter().position(|line| line.contains("one.rs")).unwrap();
    let failed = lines.iter().position(|line| line.contains("three.rs")).unwrap();
    let done = lines.iter().position(|line| line.contains("Done.")).unwrap();
    assert!(lines[first + 1].contains("two.rs"), "{lines:#?}");
    assert_eq!(failed, first + 2, "{lines:#?}");
    assert!(lines[failed..done].iter().any(|line| line.trim().is_empty()), "{lines:#?}");
}

#[test]
fn log_lines_drop_colors_and_keep_the_last_progress_redraw() {
    let lines: Vec<String> = log_lines("\x1b[32mok\x1b[0m\n10%\r55%\r100%\nabcdefghij", 6).iter().map(text).collect();
    assert_eq!(lines, [" ok", " 100%", " abcde", " fghij"]);
}

#[test]
fn full_screen_starts_short_output_under_the_header() {
    let lines = vec![vec![span("a", PLAIN)], vec![span("b", PLAIN)]];
    let rows: Vec<String> = full_screen(vec![span("head", PLAIN)], &lines, &mut 0, 7, "esc back").iter().map(text).collect();
    assert_eq!(rows, ["head", "a", "b", "", "", "", "  esc back"]);
}

#[test]
fn screen_header_shows_the_position_only_among_several() {
    assert_eq!(text(&screen_header(vec![span("ls", PLAIN)], 1, 3)), "ls · 2/3");
    assert_eq!(text(&screen_header(vec![span("ls", PLAIN)], 0, 1)), "ls");
}

#[test]
fn effort_glyph_matches_claude_codes_levels() {
    assert_eq!(["off", "minimal", "low", "medium", "high", "xhigh", "max"].map(effort_glyph), ["○", "○", "○", "◐", "●", "◉", "◈"]);
}

#[test]
fn the_image_tag_at_the_cursor_shows_its_picture_above_the_prompt() {
    let home = std::env::temp_dir().join(format!("agent-tui-composer-preview-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    app.attach(Ok(json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": png}})));
    app.frame(80, 30);
    let placement = app.kitty_placements.first().expect("a preview placement");
    assert_eq!((placement.id, placement.rows, placement.cols), (thumbnails::content_id(png), 6, 12));
    app.key(KeyEvent::from(KeyCode::Char('x')));
    app.frame(80, 30);
    assert!(app.kitty_placements.is_empty());
}

#[test]
fn a_dropped_video_becomes_a_video_tag() {
    let home = std::env::temp_dir().join(format!("agent-tui-dropped-video-{}", std::process::id()));
    let mut app = test_app(&home);
    let video = home.join("screen recording.mp4");
    std::fs::write(&video, b"not a video").unwrap();
    app.paste(&format!("'{}'", video.display()));
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(app.editor.text(), "[Video #1] ");
    assert_eq!(app.editor.expanded_text(), format!("{} ", video.display()));
    assert!(app.video_frames[&video.display().to_string()].png_base64.is_none());
}

#[test]
fn everything_above_an_open_dialog_is_dimmed_until_it_closes() {
    let home = std::env::temp_dir().join(format!("agent-tui-dim-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.push(Item::User("the question".into()));
    app.push(Item::Assistant { text: (0..60).map(|n| format!("line {n}\n\n")).chain(["https://a.dev".to_string()]).collect(), thinking: String::new() });
    app.todos.lock().unwrap().apply(&json!({"action": "create", "subject": "ship it"})).unwrap();
    // How many leading rows are dimmed; a row that is dimmed in part, or below a bright one, fails.
    let dimmed = |app: &mut App| {
        let rows = app.frame(80, 30).0;
        let marks: Vec<bool> = rows.iter().flatten().map(|s| s.style.dimmed).collect();
        assert!(marks.is_sorted_by(|a, b| a >= b), "{marks:?}");
        (rows.iter().rposition(|row| row.iter().any(|s| s.style.dimmed)).map_or(0, |row| row + 1), rows)
    };
    let (none, bright) = dimmed(&mut app);
    assert_eq!(none, 0);
    let (reply, _decision) = mpsc::channel();
    let request = Request { kind: Kind::Command, question: "Run it?", detail: "ls".into(), grant: "ls".into() };
    app.panel = Some(Panel::Permission { request, reply, index: 0, opened: Instant::now(), note: None });
    let (count, rows) = dimmed(&mut app);
    assert!(text(&rows[0]).starts_with("❯ the question"), "the pinned prompt: {:?}", text(&rows[0]));
    assert!(count > 0 && count <= app.layout.panel_top, "{count}");
    assert!(rows[..app.layout.panel_top].iter().flatten().all(|s| s.style.dimmed));
    let link = rows.iter().position(|row| text(row).contains("https://a.dev")).unwrap();
    let column = text(&rows[link]).find("https").unwrap() as u16;
    app.mouse(MouseEvent { kind: MouseEventKind::Moved, column, row: link as u16, modifiers: KeyModifiers::NONE });
    let hovered = dimmed(&mut app).1;
    assert!(app.pointer_hover, "the pointer over a link is a hand");
    assert_ne!(text(&hovered[link - 1]), text(&rows[link - 1]), "the link's tooltip, dimmed as well");
    app.hover = None;
    app.settings.dim_behind_dialogs = false;
    assert_eq!(dimmed(&mut app).0, 0);
    app.settings.dim_behind_dialogs = true;
    app.panel = Some(Panel::Rewind { index: 0, points: Vec::new(), option: None });
    assert_ne!(dimmed(&mut app).0, 0);
    app.panel = None;
    assert_eq!(dimmed(&mut app).1, bright);
}
