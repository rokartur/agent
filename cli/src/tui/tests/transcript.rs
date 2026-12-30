use super::*;

#[test]
fn a_finished_subagent_shows_its_status_counts_and_error() {
    let run = crate::agent::subagent::scan_run();
    *run.state.lock().unwrap() = crate::agent::subagent::RunState {
        tool_calls: 1,
        elapsed: Some(Duration::from_secs(319)),
        result: Some(Ok("found".into())),
        usage: Usage { input: 108, output: 33_000, ..Usage::default() },
        ..Default::default()
    };
    let rows: Vec<String> = subagent_done_lines(&run, 80).iter().map(text).collect();
    assert_eq!(rows, ["✓ sa-1 scan · 1 tool · 5m 19s · ↑108 ↓33k cache 0"]);
    *run.state.lock().unwrap() = crate::agent::subagent::RunState { tool_calls: 31, elapsed: Some(Duration::from_secs(8)), result: Some(Err("Operation aborted".into())), ..Default::default() };
    let rows: Vec<String> = subagent_done_lines(&run, 30).iter().map(text).collect();
    assert_eq!(rows, ["✗ sa-1 scan · 31 tools · 8s ", "  · Operation aborted"]);
}

#[test]
fn unknown_tool_args_read_as_key_values() {
    let input = json!({"action": "create", "subject": "Manifest: a, b", "ids": [1, 2], "q": [{"header": "Panel"}]});
    assert_eq!(tool_args("Todo", &input, Path::new("/repo")), "action: create · ids: [1, 2] · q: [{header: Panel}] · subject: Manifest: a, b");
}

#[test]
fn done_line_leads_with_the_teardrop_asterisk() {
    let item = Item::Done { took: Duration::from_secs(83), usage: Usage { input: 1200, output: 300, ..Usage::default() }, total: Duration::from_secs(600) };
    let line = &render_item(&item, 80, false, false, Path::new("/repo"))[0];
    assert!(text(line).starts_with("✻ Worked for 1m 23s · ↑"), "{}", text(line));
    assert_eq!(line[0].style, MUTED);
}

#[test]
fn prompt_rows_mark_every_row_for_copy_and_fill_no_background() {
    let rows = prompt_rows("a\nb", BRIGHT, 10);
    assert_eq!(rows.iter().map(text).collect::<Vec<_>>(), ["❯ a", "  b"]);
    assert!(rows.iter().all(|row| row[0].style == PROMPT_LEAD && row.iter().all(|s| s.style.bg.is_none())));
}

#[test]
fn user_prompt_sits_on_a_full_width_band() {
    let rows = render_item(&Item::User("a\nb".into()), 6, false, false, Path::new("/repo"));
    assert_eq!(rows.iter().map(text).collect::<Vec<_>>(), ["❯ a   ", "  b   "]);
    assert!(rows.iter().flatten().all(|s| s.style.bg == Some(PROMPT_BG)));
}

#[test]
fn collapsed_tool_header_is_one_line_even_for_long_bash_and_errors() {
    let ok = ("total 1\n".to_string(), false);
    let long = json!({"command": "echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"});
    let rows: Vec<String> = render_tool("Bash", &long, Some(&ok), 20, false, Path::new("/repo")).iter().map(text).collect();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].chars().count() <= 20, "{rows:?}");
    let failed = ("no such file\n".to_string(), true);
    assert_eq!(render_tool("Read", &json!({"file_path": "x"}), Some(&failed), 40, false, Path::new("/repo")).len(), 1);
}

#[test]
fn collapsed_tool_row_ends_with_its_result_and_keeps_its_arguments_gray() {
    let row = |name: &str, input: Value, output: &str, failed: bool| render_tool(name, &input, Some(&(output.to_string(), failed)), 80, false, Path::new("/repo")).remove(0);
    let read = row("Read", json!({"file_path": "/repo/src/a.rs"}), "1\n", false);
    assert_eq!(text(&read), format!("{CIRCLE} Read(src/a.rs) · 1"));
    assert_eq!(read[2].style, TOOL_ARGS);
    let failed = row("Bash", json!({"command": "cargo test"}), "running\ntest x ... FAILED\n\n", true);
    assert_eq!(text(&failed), format!("{CIRCLE} Bash(cargo test) · test x ... FAILED"));
    assert_eq!(failed[0].style, ERROR);
    assert_eq!(text(&row("Bash", json!({"command": "pwd"}), "\n/repo\n", false)), format!("{CIRCLE} Bash(pwd) · /repo"));
    assert_eq!(text(&row("Bash", json!({"command": "true"}), "", false)), format!("{CIRCLE} Bash(true)"));
    assert!(running_seconds(Some(Instant::now())).is_empty());
    assert_eq!(text(&running_seconds(Instant::now().checked_sub(Duration::from_secs(4)))), " · 4s");
}

#[test]
fn collapsed_multi_line_output_shows_its_first_two_rows_and_how_many_more() {
    let rows = |output: &str| render_tool("Read", &json!({"file_path": "/repo/a.rs"}), Some(&(output.to_string(), false)), 80, false, Path::new("/repo")).iter().map(text).collect::<Vec<_>>();
    assert_eq!(rows("\n1\n2\n3\n"), [format!("{CIRCLE} Read(a.rs)"), "  ⎿ 1".into(), "    2".into(), "    … +1 lines (ctrl+o to expand)".into()]);
    assert_eq!(rows("1\n2"), [format!("{CIRCLE} Read(a.rs)"), "  ⎿ 1".into(), "    2".into()]);
}

#[test]
fn thinking_shows_two_rows_under_a_mark_until_ctrl_o_shows_it_all() {
    let reply = Item::Assistant { text: "Done.".into(), thinking: "one\ntwo\nthree".into() };
    let rows = |full| render_item(&reply, 40, false, full, Path::new("/repo")).iter().map(text).collect::<Vec<_>>();
    assert_eq!(rows(false), ["∴ one", "  two", "    … +1 lines (ctrl+o to expand)", "", &format!("{CIRCLE} Done.")]);
    assert_eq!(rows(true), ["∴ one", "  two", "  three", "", &format!("{CIRCLE} Done.")]);
    // A span drops these control characters, and the line break before one is then the end.
    assert_eq!(thinking_lines("one\n\u{2}", 40, true).iter().map(text).collect::<Vec<_>>(), ["∴ one"]);
    assert!(thinking_lines("\u{2}", 40, true).is_empty());
}

/// Thinking as `thinking_lines` draws it, wrapped in one piece.
fn wrapped_whole(thinking: &str, width: usize, full: bool) -> Vec<Line> {
    let mut rows = wrap(&[span(thinking.trim(), MUTED.italic())], width, &vec![span("  ", PLAIN)]);
    rows[0][0] = span("∴ ", MUTED);
    let hidden = rows.len().saturating_sub(PREVIEW_LINES);
    if !full && hidden > 0 {
        rows.truncate(PREVIEW_LINES);
        rows.push(vec![span(format!("    … +{hidden} lines (ctrl+o to expand)"), MUTED)]);
    }
    rows
}

/// The rows without their link ids, which are new in every draw.
fn drawn(lines: &[Line]) -> Vec<Line> {
    lines.iter().map(|line| line.iter().map(|s| Span { link_id: None, ..s.clone() }).collect()).collect()
}

#[test]
fn streamed_thinking_draws_at_every_step_as_it_would_whole() {
    let home = std::env::temp_dir().join(format!("agent-tui-thinking-stream-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let start = " \n\n**Plan** the 漢字漢字漢字 e\u{301}e\u{301} and 👩\u{200D}👩\u{200D}👧 in one row\n\n\n- one\ttab\n  two \u{200B} hidden\nم\n\u{200D}ب\r\n";
    let thinking = format!("{start}see https://a.dev/a/path/that/breaks and\n{}\nlast words  \n\n ", "solid".repeat(50));
    let other = format!("{start}see something else\nthis time");
    app.agent_event(Event::Thinking("An older thought\nof two lines".into()));
    // Each view stays for five chunks: one alone is a plain stream, several are Ctrl+O and a resize in the middle.
    let stream = |app: &mut App, text: &str, step: usize, views: &[(usize, bool)]| {
        for (at, chunk) in text.chars().collect::<Vec<_>>().chunks(step).enumerate() {
            app.agent_event(Event::Thinking(chunk.iter().collect()));
            if at == 20 {
                app.agent_event(Event::Text("Half an answer.".into()));
            }
            let (width, full) = views[at / 5 % views.len()];
            // A new view draws every entry again, the older thinking last.
            for entry in app.entries.iter_mut().rev() {
                entry.lines(width, false, full, true, Path::new("/"));
            }
            let entry = app.entries.last_mut().unwrap();
            let rows = drawn(entry.lines(width, false, full, true, Path::new("/")));
            let Item::Assistant { text, thinking } = &entry.item else { panic!("no reply") };
            let whole = if thinking.trim().is_empty() { Vec::new() } else { drawn(&wrapped_whole(thinking, width, full)) };
            assert_eq!(rows[..whole.len()], whole, "width {width}, full {full}, after {thinking:?}");
            assert!(rows.len() == whole.len() || !text.is_empty(), "width {width}, full {full}, after {thinking:?}");
        }
    };
    for views in [&[(30, false)][..], &[(30, true)], &[(9, true)], &[(200, false)], &[(30, false), (30, true), (12, true)]] {
        for step in [1, 7] {
            app.push(Item::User("go".into()));
            stream(&mut app, &thinking[..start.len() + 9], step, views);
            app.agent_event(Event::Notice("Connection lost, retrying".into()));
            stream(&mut app, &other, step, views);
            app.take_back(RewindPoint { at: 0, text: "go".into(), images: Vec::new() });
            app.push(Item::User("go".into()));
            stream(&mut app, &thinking, step, views);
        }
    }
}

#[test]
fn a_chunk_of_thinking_wraps_only_what_follows_the_last_line_break() {
    let home = std::env::temp_dir().join(format!("agent-tui-thinking-chunk-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    // Every wrap gives a link a new id.
    let link_id = |app: &mut App| app.transcript_tail(80, 1000).0.iter().flatten().find(|s| s.link.as_deref() == Some("https://a.dev")).unwrap().link_id;
    app.agent_event(Event::Thinking("https://a.dev\nnext li".into()));
    let first = link_id(&mut app);
    app.agent_event(Event::Thinking("ne\nand more".into()));
    assert_eq!(link_id(&mut app), first);
    app.agent_event(Event::Text("The answer.".into()));
    assert_eq!(link_id(&mut app), first);
}

#[test]
fn remembered_thinking_is_wrapped_again_for_a_terminal_that_draws_glyphs_wide() {
    let home = std::env::temp_dir().join(format!("agent-tui-thinking-wide-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.expanded = true;
    app.agent_event(Event::Thinking(format!("{}\nlast", "•".repeat(60))));
    let bullets = |app: &mut App| app.frame(80, 40).0.iter().filter(|row| text(row).contains('•')).count();
    assert_eq!(bullets(&mut app), 1);
    let (mut wide, _lines) = server::Client::fake(1);
    wide.ambiguous_wide = true;
    app.add_client(wide);
    assert_eq!(bullets(&mut app), 2);
}

#[test]
fn expanded_tool_call_puts_the_output_under_a_hook() {
    let result = ("total 1\na.txt  6B\n".to_string(), false);
    let lines = render_tool("Bash", &json!({"command": "ls", "timeout": 10000}), Some(&result), 40, true, Path::new("/repo"));
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(rows, [format!("{CIRCLE} Bash(ls (timeout 10000 ms))"), "  ⎿ total 1".into(), "    a.txt  6B".into()]);
}

#[test]
fn a_code_call_is_headed_by_its_first_line_and_shows_the_script_when_expanded() {
    let input = json!({"code": "\n  const files = await $`ls`;\n\tif (files) {\n    return files;\n  }\n"});
    let result = ("a.txt".to_string(), false);
    let rows = |expanded: bool| render_tool("Code", &input, Some(&result), 60, expanded, Path::new("/repo")).iter().map(text).collect::<Vec<_>>();
    assert_eq!(rows(false), [format!("{CIRCLE} Code(const files = await $`ls`;) · a.txt")]);
    assert_eq!(rows(true), [format!("{CIRCLE} Code(const files = await $`ls`;)"), "      if (files) {".into(), "      return files;".into(), "    }".into(), "  ⎿ a.txt".into()]);
}

#[test]
fn a_scripts_calls_show_under_its_code_row_between_its_code_and_its_result() {
    let home = std::env::temp_dir().join(format!("agent-tui-script-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let start = |id: &str, name: &str, input| Event::ToolStart { id: id.into(), name: name.into(), input };
    let end = |id: &str, output: &str| Event::ToolEnd { id: id.into(), output: output.into(), is_error: false, wrote: None };
    app.agent_event(start("c1", "Code", json!({"code": "await $`ls`;\nreturn 1;"})));
    app.agent_event(start("c1-1", "Bash", json!({"command": "ls"})));
    app.agent_event(end("c1-1", "a.txt"));
    app.agent_event(start("c10-1", "Read", json!({"file_path": "x"})));
    app.agent_event(end("c1", "1"));
    let rows = |expanded| app.entries[app.header_len..].iter().flat_map(|entry| render_item(&entry.item, 60, expanded, false, Path::new("/repo"))).map(|row| text(&row)).collect::<Vec<_>>();
    assert_eq!(rows(false), [format!("{CIRCLE} Code(await $`ls`;) · 1"), format!("  {CIRCLE} Bash(ls) · a.txt"), format!("{CIRCLE} Read(x)")]);
    assert_eq!(rows(true), [format!("{CIRCLE} Code(await $`ls`;)"), "  return 1;".into(), format!("  {CIRCLE} Bash(ls)"), "    ⎿ a.txt".into(), "  ⎿ 1".into(), format!("{CIRCLE} Read(x)")]);
}

#[test]
fn a_question_call_shows_the_answers_or_what_was_declined() {
    let options = json!([{"label": "pg"}, {"label": "sqlite"}]);
    let input = json!({"questions": [{"question": "Which db?", "header": "DB", "options": options}, {"question": "Where?", "header": "Place", "options": options}]});
    assert!(render_tool("AskUserQuestion", &input, None, 60, false, Path::new("/repo")).is_empty(), "the panel shows an open question");
    let rows = |output: &str, is_error| render_tool("AskUserQuestion", &input, Some(&(output.to_string(), is_error)), 60, false, Path::new("/repo")).iter().map(text).collect::<Vec<_>>();
    let answered = "Your questions have been answered: \"Which db?\"=\"sqlite\", \"Where?\"=\"pg\". You can now continue with these answers in mind.";
    assert_eq!(rows(answered, false), [format!("{CIRCLE} Answered the agent's questions:"), "  ⎿  · Which db? → sqlite".into(), "     · Where? → pg".into()]);
    let declined = [format!("{CIRCLE} Declined to answer the agent's questions:"), "  ⎿  · Which db? (pg / sqlite)".into(), "     · Where? (pg / sqlite)".into()];
    assert_eq!(rows(crate::tools::ask::REJECTED, true), declined);
}

#[test]
fn update_todos_marks_each_task_and_strikes_through_the_done_ones() {
    let task = |subject: &str, status| Task { id: 1, subject: subject.into(), description: None, active_form: None, status };
    let lines = update_todos_lines(&[task("review", Status::Completed), task("fix", Status::InProgress), task("test", Status::Pending)], 40);
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(rows, [format!("{CIRCLE} Update Todos"), "  ⎿ ✓ review".into(), "    • fix".into(), "    ○ test".into()]);
    let running: Vec<String> = render_tool("Todo", &json!({"action": "create", "subject": "x"}), None, 40, false, Path::new("/repo")).iter().map(text).collect();
    assert_eq!(running, [format!("{CIRCLE} Update Todos")]);
    assert!(lines[1][1].style == OK && lines[1][2].style.strikethrough && lines[2][1].style.bold && lines[3][1].style == DIM && lines[3][2].style == PLAIN);
}

#[test]
fn a_running_tool_shows_its_progress_under_its_row_until_it_ends() {
    let tool = |result: Option<(String, bool)>| Item::Tool {
        id: "t1".into(),
        name: "Video".into(),
        input: json!({"source": "a.mp4"}),
        result,
        progress: Some("transcribing 0:10 / 1:00".into()),
        started: None,
        calls: Vec::new(),
    };
    let rows = |item: &Item| render_item(item, 80, false, false, Path::new("/repo")).iter().map(text).collect::<Vec<_>>();
    assert_eq!(rows(&tool(None)), [format!("{CIRCLE} Video(source: a.mp4)"), "  ⎿ transcribing 0:10 / 1:00".into()]);
    assert_eq!(rows(&tool(Some(("done".into(), false)))), [format!("{CIRCLE} Video(source: a.mp4) · done")]);
}

#[test]
fn the_collapsed_transcript_folds_a_run_of_finished_calls_into_one_row() {
    let home = std::env::temp_dir().join(format!("agent-tui-calls-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let call = |name: &str, input: Value, result: Option<(&str, bool)>| Item::Tool {
        id: String::new(),
        name: name.into(),
        input,
        result: result.map(|(out, error)| (out.into(), error)),
        progress: None,
        started: None,
        calls: Vec::new(),
    };
    app.push(call("Read", json!({"file_path": "a.rs"}), Some(("ok", false))));
    app.push(call("Read", json!({"paths": ["b.rs", "c.rs"]}), Some(("ok", false))));
    app.push(call("Grep", json!({"pattern": "x"}), Some(("ok", false))));
    app.push(call("Edit", json!({"file_path": "a.rs"}), Some(("ok", false))));
    app.push(call("Edit", json!({"file_path": "a.rs"}), Some(("ok", false))));
    app.push(call("Bash", json!({"command": "false"}), Some(("boom", true))));
    app.push(call("Bash", json!({"command": "ls"}), None));
    let tail = |app: &mut App, rows: usize| {
        let all = app.transcript_tail(80, 100).0.iter().map(text).collect::<Vec<_>>();
        all[all.len() - rows..].to_vec()
    };
    assert_eq!(tail(&mut app, 3), [format!("{CIRCLE} Read 3 files, searched 1 pattern, edited 1 file · ctrl+o"), format!("{CIRCLE} Bash(false) · boom"), format!("{CIRCLE} Bash(ls)")]);
    app.expanded = true;
    assert_eq!(tail(&mut app, 13)[..4], [format!("{CIRCLE} Read(a.rs)"), "  ⎿ ok".into(), format!("{CIRCLE} Read(b.rs, c.rs)"), "  ⎿ ok".into()]);
}

#[test]
fn group_tools_turn_folds_everything_before_the_answer() {
    let home = std::env::temp_dir().join(format!("agent-tui-turn-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let call = |name: &str, input: Value| Item::Tool { id: String::new(), name: name.into(), input, result: Some(("ok".into(), false)), progress: None, started: None, calls: Vec::new() };
    let reply = |text: &str, thinking: &str| Item::Assistant { text: text.into(), thinking: thinking.into() };
    app.push(Item::User("go".into()));
    app.push(reply("", "plan"));
    app.push(call("Read", json!({"file_path": "a.rs"})));
    app.push(reply("checking", ""));
    app.push(call("Bash", json!({"command": "ls"})));
    app.push(reply("Done.", ""));
    let tail = |app: &mut App, rows: usize| {
        let all = app.transcript_tail(80, 100).0.iter().map(text).collect::<Vec<_>>();
        all[all.len() - rows..].to_vec()
    };
    assert_eq!(
        tail(&mut app, 9),
        ["∴ plan", "", &format!("{CIRCLE} Read(a.rs) · ok"), "", &format!("{CIRCLE} checking"), "", &format!("{CIRCLE} Bash(ls) · ok"), "", &format!("{CIRCLE} Done.")],
        "run folds only calls in a row"
    );
    app.settings.group_tools = "turn".into();
    assert_eq!(tail(&mut app, 4), ["", &format!("{CIRCLE} Worked · read 1 file, ran 1 command · ctrl+o"), "", &format!("{CIRCLE} Done.")]);
}

#[test]
fn group_tools_turn_draws_the_status_in_its_row_and_gives_it_the_done_line() {
    let home = std::env::temp_dir().join(format!("agent-tui-live-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.settings.group_tools = "turn".into();
    app.working = Some(Instant::now());
    let tail = |app: &mut App, rows: usize| {
        let all = app.transcript_tail(80, 100).0.iter().map(text).collect::<Vec<_>>();
        all[all.len() - rows..].to_vec()
    };
    // The animated glyph changes from frame to frame.
    let live = |app: &mut App| tail(app, 1)[0].chars().skip(1).collect::<String>();
    app.push(Item::User("go".into()));
    assert_eq!(tail(&mut app, 2)[0], "");
    assert_eq!(live(&mut app), " Working… · 0s · ↓ 0 tokens");
    app.push(Item::Assistant { text: String::new(), thinking: "plan".into() });
    assert_eq!(tail(&mut app, 1), ["  ⎿ plan"]);
    assert_eq!(tail(&mut app, 2)[0].chars().skip(1).collect::<String>(), " Working… · 0s · ↓ 0 tokens · ctrl+o");
    let bash = |result: Option<(String, bool)>| Item::Tool { id: String::new(), name: "Bash".into(), input: json!({"command": "ls"}), result, progress: None, started: None, calls: Vec::new() };
    app.push(bash(None));
    app.entries.last_mut().unwrap().item =
        Item::Tool { id: String::new(), name: "Bash".into(), input: json!({"command": "ls"}), result: None, progress: Some("12 files".into()), started: None, calls: Vec::new() };
    assert_eq!(tail(&mut app, 1), ["  ⎿ Bash ls · 12 files"]);
    assert_eq!(tail(&mut app, 2)[0].chars().skip(1).collect::<String>(), " Working… · ran 1 command · 0s · ↓ 0 tokens · ctrl+o");
    let screen = app.frame(80, 30).0.iter().map(text).collect::<Vec<_>>();
    assert_eq!(screen.iter().filter(|row| row.contains("tokens")).count(), 1, "{screen:#?}");
    app.entries.last_mut().unwrap().item = bash(Some(("ok".into(), false)));
    app.push(Item::Assistant { text: String::new(), thinking: "**Checking the wait**\nwhy".into() });
    assert_eq!(tail(&mut app, 1), ["  ⎿ Checking the wait"]);
    let answer = app.entries.last_mut().unwrap();
    answer.item = Item::Assistant { text: "Done.".into(), thinking: "**Checking the wait**\nwhy".into() };
    answer.cache = None;
    let rows = tail(&mut app, 3);
    assert_eq!(rows[1..], ["", &format!("{CIRCLE} Done.")], "the answer's thinking stays folded");
    let answer = app.entries.last_mut().unwrap();
    answer.item = Item::Assistant { text: "Done.".into(), thinking: " \n".into() };
    answer.cache = None;
    assert_eq!(tail(&mut app, 2), ["", &format!("{CIRCLE} Done.")], "blank thinking cuts no answer row");
    let answer = app.entries.last_mut().unwrap();
    answer.item = Item::Assistant { text: "Done.".into(), thinking: "one\n\ntwo\nthree\nfour".into() };
    answer.cache = None;
    assert_eq!(tail(&mut app, 3)[1..], ["", &format!("{CIRCLE} Done.")], "a blank thinking paragraph and the more-lines row stay folded");
    let answer = app.entries.last_mut().unwrap();
    answer.item = Item::Assistant { text: "Done.".into(), thinking: "**Checking the wait**\nwhy".into() };
    answer.cache = None;
    app.push(Item::Done { took: Duration::from_secs(41), usage: Usage { input: 1200, output: 300, ..Usage::default() }, total: Duration::from_secs(600) });
    app.working = None;
    assert_eq!(tail(&mut app, 3), [format!("{CIRCLE} Worked for 41s · ran 1 command · ↑1k ↓300 · ctrl+o"), "".into(), format!("{CIRCLE} Done.")]);
}

#[test]
fn reading_a_skill_file_shows_the_skill_name() {
    let result = ("body".to_string(), false);
    let lines = render_tool("Read", &json!({"file_path": "/x/skills/verify-web-app/SKILL.md"}), Some(&result), 80, false, Path::new("/repo"));
    assert_eq!(text(&lines[0]), format!("{CIRCLE} Skill(verify-web-app) (ctrl+o to expand)"));
}

#[test]
fn mcp_tool_shows_its_name_and_server() {
    let lines = render_tool("mcp__vexdock__get_service", &json!({"service_id": "s1"}), None, 80, false, Path::new("/repo"));
    assert_eq!(text(&lines[0]), format!("{CIRCLE} GetService(service_id: s1) MCP: vexdock"));
}

#[test]
fn tool_rows_show_paths_relative_to_the_working_directory() {
    let ok = ("body".to_string(), false);
    let row = |name: &str, input: Value| text(&render_tool(name, &input, Some(&ok), 80, false, Path::new("/repo"))[0]);
    assert_eq!(row("Read", json!({"file_path": "/repo/src/a.rs"})), format!("{CIRCLE} Read(src/a.rs) · body"));
    assert_eq!(row("Read", json!({"paths": ["/repo/a.rs", "/etc/hosts"]})), format!("{CIRCLE} Read(a.rs, /etc/hosts) · body"));
    assert_eq!(row("Grep", json!({"pattern": "fn", "path": "/repo"})), format!("{CIRCLE} Grep(fn in .) · body"));
    assert_eq!(row("Write", json!({"file_path": "/repository/a.rs"})), format!("{CIRCLE} Write(/repository/a.rs) · body"));
}

#[test]
fn edit_rows_count_the_changed_lines_in_place_of_anchors() {
    let result = (" AAAA│keep\n-BBBB│old\n+CCCC│new\n+DDDD│more\n\n[lsp] 1 new error in a.rs:\n+1 more".to_string(), false);
    let row = |input: Value| text(&render_tool("ReplaceLines", &input, Some(&result), 80, false, Path::new("/repo"))[0]);
    assert_eq!(row(json!({"file_path": "/repo/a.rs", "remove_from": "BBBB", "remove_to": "BBBB"})), format!("{CIRCLE} ReplaceLines(a.rs) +2 -1"));
    assert_eq!(row(json!({"remove_from": "BBBB", "remove_to": "BBBB"})), format!("{CIRCLE} ReplaceLines +2 -1"));
}

#[test]
fn log_row_wraps_under_its_source() {
    let lines = system_lines("✗", "error", "aaa bbb ccc\nddd", ERROR, 14);
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(rows, ["✗ error: aaa", "  bbb ccc", "  ddd"]);
}

#[test]
fn a_tabbed_log_row_wraps_its_description_under_the_description_column() {
    let lines = system_lines("·", "help", "2 commands\n/plan\taaa bbb ccc\n/btw\t", DIM, 16);
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(rows, ["· help: 2 ", "  commands", "  /plan aaa bbb ", "        ccc", "  /btw "]);
}

#[test]
fn a_peer_message_folds_to_its_sender_and_unfolds_as_markdown() {
    let item = Item::Peer { source: "peer ab".into(), text: "Done.\n\n| a | b |\n|---|---|\n| 1 | 2 |".into() };
    let rows = |expanded| render_item(&item, 40, expanded, false, Path::new("/repo")).iter().map(text).collect::<Vec<_>>();
    let folded = rows(false);
    assert_eq!(folded.len(), 1);
    assert!(folded[0].starts_with("ℹ peer ab: ") && folded[0].ends_with(" lines · ctrl+o"), "{folded:?}");
    let unfolded = rows(true);
    assert_eq!(unfolded[0], "ℹ peer ab:");
    assert!(unfolded.len() > 3 && !unfolded.iter().any(|row| row.contains("|---")), "{unfolded:?}");
}

#[test]
fn a_system_line_takes_its_mark_and_color_from_its_tone() {
    let row = |tone| render_item(&Item::System { source: "trust".into(), text: "x".into(), tone }, 40, false, false, Path::new("/repo")).remove(0);
    let look = |line: &Line| (text(line), line[0].style, line.last().unwrap().style);
    assert_eq!(look(&row(Tone::Info)), ("ℹ trust: x".to_string(), SYSTEM, NOTICE_TEXT));
    assert_eq!(look(&row(Tone::Updated)), ("✓ trust: x".to_string(), UPDATED, UPDATED));
    assert_eq!(look(&row(Tone::Warn)), ("! trust: x".to_string(), WARN, NOTICE_TEXT));
    assert_eq!(look(&row(Tone::Error)), ("✗ trust: x".to_string(), ERROR, ERROR));
}

#[test]
fn edit_diff_colors_added_green_removed_red_context_gray() {
    let result = (" AAAA│keep\n-BBBB│old\n+CCCC│new".to_string(), false);
    let lines = render_tool("ReplaceLines", &json!({"file_path": "a.rs"}), Some(&result), 40, true, Path::new("/repo"));
    let colors: Vec<Style> = lines[1..].iter().map(|line| line[1].style).collect();
    assert_eq!(colors, [TOOL_ARGS, ERROR.on(52), OK.on(22)]);
}

#[test]
fn history_pairs_tool_results_with_their_calls() {
    let messages = [
        json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "a"}}]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "x", "is_error": true}]}),
        json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t2", "name": "Video", "input": {"source": "a.mp4"}}]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t2", "content": [{"type": "text", "text": "frames"}, {"type": "image", "source": {}}]}]}),
    ];
    let items = history_items(&messages);
    assert!(matches!(&items[0], Item::Tool { result: Some((out, true)), .. } if out == "x"));
    assert!(matches!(&items[1], Item::Tool { result: Some((out, false)), .. } if out == "frames"));
}

#[test]
fn history_shows_agent_added_texts_as_notices() {
    let shell = json!({"type": "text", "text": "Ran `cd ..`\n```\nmoved\n```"});
    let messages = [json!({"role": "user", "content": [shell, {"type": "text", "text": "go"}]})];
    let items = history_items(&messages);
    assert!(matches!(&items[0], Item::System { source, text, .. } if source == "shell" && text == "Ran `cd ..`"));
    assert!(matches!(&items[1], Item::User(text) if text == "go"));
}

#[test]
fn history_shows_an_edit_hook_report_whole() {
    let messages = [json!({"role": "user", "content": [{"type": "text", "text": "[edit-hooks] tsc failed:\nerror TS2322"}]})];
    let items = history_items(&messages);
    assert!(matches!(&items[0], Item::System { source, text, tone: Tone::Error } if source == "edit-hooks" && text == "tsc failed:\nerror TS2322"), "{:?}", items.len());
}

#[test]
fn history_shows_an_expanded_skill_as_its_command() {
    let skill = "<skill name=\"ship\" location=\"/s/ship/SKILL.md\">\nReferences are relative to /s/ship.\n\nShip it.\n</skill>";
    let messages = [json!({"role": "user", "content": [{"type": "text", "text": skill}]}), json!({"role": "user", "content": [{"type": "text", "text": format!("{skill}\n\nARGUMENTS: pr cli/")}]})];
    let items = history_items(&messages);
    assert!(matches!(&items[0], Item::User(text) if text == "/skill:ship"));
    assert!(matches!(&items[1], Item::User(text) if text == "/skill:ship pr cli/"));
}

#[test]
fn image_tags_sit_right_under_their_prompt() {
    let prompt = Item::User("see [Image #1]".into());
    let images = Item::Images(vec!["[Image #1]".into()]);
    assert!(!blank_between(&prompt, &images));
    assert!(blank_between(&images, &Item::User("next".into())));
    assert!(blank_between(&prompt, &Item::User("next".into())));
}

#[test]
fn edit_shows_compact_inline_diff_by_default_and_collapses_large_diffs() {
    let diff = "- old_line\r\n+ new_line\r\n";
    let item = Item::Tool { id: "1".into(), name: "Edit".into(), input: json!({"file_path": "src/a.rs"}), result: Some((diff.into(), false)), progress: None, started: None, calls: Vec::new() };
    let shown: Vec<String> = render_item_opts(&item, 80, false, false, true, Path::new("/repo")).iter().map(text).collect();
    assert_eq!(shown.len(), 3, "{shown:?}");
    assert!(shown[1].contains("- old_line") && !shown[1].contains('\r'));
    assert!(shown[2].contains("+ new_line") && !shown[2].contains('\r'));

    // With inline_diffs disabled, only the header row is shown when collapsed.
    let hidden: Vec<String> = render_item_opts(&item, 80, false, false, false, Path::new("/repo")).iter().map(text).collect();
    assert_eq!(hidden.len(), 1, "{hidden:?}");

    // Large diffs collapse cleanly with a `more lines` hint.
    let big_diff = (1..=30).map(|i| format!("+ line {i}")).collect::<Vec<_>>().join("\n");
    let big = Item::Tool { id: "2".into(), name: "Edit".into(), input: json!({"file_path": "src/a.rs"}), result: Some((big_diff, false)), progress: None, started: None, calls: Vec::new() };
    let collapsed: Vec<String> = render_item_opts(&big, 80, false, false, true, Path::new("/repo")).iter().map(text).collect();
    assert!(collapsed.last().unwrap().contains("+16 lines (ctrl+o to expand)"), "{collapsed:?}");
}
