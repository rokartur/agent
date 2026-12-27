//! `transcript-model.test.ts`: what the transcript shows of a thread's rows and what each row offers (CHAT-45, 53, 54,
//! 55, 60, 65, 68, 69). A row's id is its place unless the test names one.

use serde_json::json;

use super::super::rows::{Footer, Permission, Question, Timing, TurnEnd};
use super::*;

fn number(bodies: Vec<Body>) -> Vec<Rc<Row>> {
    bodies.into_iter().enumerate().map(|(ix, body)| Rc::new(Row { id: ix as i64, body })).collect()
}

fn numbered_from(first: i64, bodies: Vec<Body>) -> Vec<Rc<Row>> {
    number(bodies).iter().map(|row| Rc::new(Row { id: row.id + first, body: row.body.clone() })).collect()
}

fn user(text: &str) -> Body {
    Body::User { text: text.into(), attachments: Vec::new(), seq: None, at: None }
}

fn prompt(text: &str, seq: u64) -> Body {
    Body::User { text: text.into(), attachments: Vec::new(), seq: Some(seq), at: None }
}

fn text(body: &str) -> Body {
    Body::Text(body.into())
}

fn call(title: &str, status: &str) -> Call {
    Call { id: title.into(), title: title.into(), kind: "execute".into(), status: status.into(), ..Call::default() }
}

fn tools(calls: Vec<Call>) -> Body {
    Body::Tools { calls: calls.into_iter().map(Rc::new).collect(), cards: Vec::new() }
}

fn done(title: &str) -> Call {
    call(title, "completed")
}

fn footer(start: usize, reason: Option<&str>) -> Body {
    let ended = reason.map(|reason| TurnEnd { at: 9, reason: reason.into(), tokens: None, cost: None });
    Body::Footer(Footer { started: 0, timing: None, start, cost_before: None, compacted: false, ended, turn: None })
}

fn over(start: usize) -> Body {
    footer(start, Some("end_turn"))
}

fn trigger(start: usize, turn: u64, reason: Option<&str>) -> Body {
    let Body::Footer(footer) = footer(start, reason) else { unreachable!() };
    Body::Footer(Footer { turn: Some(turn), ..footer })
}

fn banner(text: &str) -> Body {
    Body::Banner { text: text.into(), rate_limit: false, at: None }
}

fn question(asked: &str, answer: Option<&str>) -> Body {
    Body::Question(Question {
        request: "question-1".into(),
        message: asked.into(),
        schema: json!({"properties": {"q0": {"description": asked}}}),
        field: String::new(),
        choices: Vec::new(),
        proposal: false,
        answer: answer.map(String::from),
    })
}

/// Each shown row as `kind: text`.
fn list(rows: &Rows) -> Vec<String> {
    let line = |row: &Rc<Row>| match &row.body {
        Body::Tools { calls, .. } => format!("tools: {}", calls.iter().map(|call| call.title.as_str()).collect::<Vec<_>>().join(", ")),
        Body::Footer(footer) => format!("footer: {}", footer.ended.as_ref().map_or("running", |end| end.reason.as_str())),
        Body::User { text, .. } => format!("user: {text}"),
        Body::Text(text) => format!("text: {text}"),
        Body::Thought(text) => format!("thought: {text}"),
        Body::Banner { text, .. } => format!("banner: {text}"),
        Body::Report { text, .. } => format!("report: {text}"),
        _ => super::super::rows::tests::kind(row).into(),
    };
    rows.iter().map(line).collect()
}

fn cards(row: &Row) -> Vec<&str> {
    if let Body::Tools { cards, .. } = &row.body { cards.iter().map(|call| call.title.as_str()).collect() } else { Vec::new() }
}

fn shown(rows: &Rows, tool_calls: ToolCalls, folded: &[i64]) -> Shown {
    shown_rows(rows, &Options { tool_calls, streaming: Streaming::Live, finding: false, folded: &folded.iter().copied().collect() }, &mut Copies::default())
}

fn show(bodies: Vec<Body>, tool_calls: ToolCalls) -> Vec<String> {
    list(&shown(&number(bodies), tool_calls, &[]).rows)
}

/// Two finished turns, then one running: work, an intermediate reply, the last reply.
fn thread() -> Vec<Rc<Row>> {
    number(vec![
        user("one"),
        over(1),
        Body::Thought("hmm".into()),
        tools(vec![done("ls"), call("cargo build", "failed")]),
        text("first look"),
        text("answer one"),
        user("two"),
        over(7),
        Body::Plan(Vec::new()),
        tools(vec![done("cat")]),
        text("answer two"),
        Body::Permission(Permission { subagent: None, request: 1.into(), title: "Allow rm".into(), options: Vec::new(), tool: Value::Null, answer: Some("Deny".into()) }),
        user("three"),
        tools(vec![call("grep", "in_progress"), done("sed")]),
        text("still typing"),
        footer(13, None),
    ])
}

#[test]
fn the_open_question_replaces_only_its_own_running_preview() {
    let ask = |asked: &str, status: &str| Call { input: json!({"questions": [{"question": asked}]}), ..call("AskUserQuestion {}", status) };
    let (running, preview) = ("in_progress", "tools: AskUserQuestion {}".to_string());
    let form = || question("Which colour?", None);
    assert_eq!(show(vec![form(), banner("Provider error")], ToolCalls::Zen), ["question", "banner: Provider error"]);
    let rows = number(vec![user("pick"), tools(vec![ask("Which colour?", running)]), form(), footer(1, None)]);
    let drawn = shown(&rows, ToolCalls::All, &[]);
    assert_eq!(list(&drawn.rows), ["user: pick", "footer: running", "question"]);
    assert_eq!(drawn.source[2], 2);
    assert!(!list(&shown(&rows, ToolCalls::Failed, &[]).rows).contains(&preview));
    assert_eq!(show(vec![tools(vec![done("ls"), ask("Which colour?", running)]), form(), footer(0, None)], ToolCalls::All), ["footer: running", "tools: ls", "question"]);
    for (bodies, mode) in [
        (vec![tools(vec![ask("Which colour?", running)]), question("Which colour?", Some("answered")), footer(0, None)], ToolCalls::All),
        (vec![tools(vec![ask("Which colour?", running)]), form()], ToolCalls::All),
        (vec![tools(vec![ask("Which colour?", "failed")]), form(), footer(0, None)], ToolCalls::Failed),
        (vec![tools(vec![ask("Another?", running)]), form(), footer(0, None)], ToolCalls::All),
    ] {
        assert!(show(bodies, mode).contains(&preview));
    }
}

#[test]
fn rows_above_a_clear_count_in_no_prompt_turn_fork_retry_or_opening_row() {
    let rows = numbered_from(-3, vec![user("old"), text("old reply"), Body::Divider("New session".into()), user("new"), text("new reply"), user("newer")]);
    assert_eq!((prompts_before(&rows, 5), turns_through(&rows, 4)), (1, 1));
    assert_eq!(turn_starts(&rows), [3, 5]);
    assert_eq!((opening_row(&rows), opening_row(&rows[..3])), (Some(5), None));
    assert_eq!((fork_turns(&rows, 1), fork_turns(&rows, 4)), (None, Some(1)));
    assert_eq!(retry_of(&numbered_from(-2, vec![user("old"), banner("failed")]), 1), None);
}

#[test]
fn all_shows_every_row_and_the_running_turns_head_right_after_its_prompt() {
    let rows = thread();
    let drawn = shown(&rows, ToolCalls::All, &[]);
    assert_eq!(list(&drawn.rows)[12..], ["user: three", "footer: running", "tools: grep, sed", "text: still typing"]);
    assert_eq!(drawn.rows.len(), rows.len());
    assert_eq!((drawn.source[4], drawn.source[13], drawn.source[14]), (4, 15, 13));
    assert_eq!(shown(&rows[..12], ToolCalls::All, &[]).rows, rows[..12]);
}

#[test]
fn each_mode_hides_its_calls_and_approvals_stay() {
    let rows = thread();
    assert_eq!(
        list(&shown(&rows, ToolCalls::Failed, &[]).rows),
        [
            "user: one",
            "footer: end_turn",
            "thought: hmm",
            "tools: cargo build",
            "text: first look",
            "text: answer one",
            "user: two",
            "footer: end_turn",
            "plan",
            "text: answer two",
            "permission",
            "user: three",
            "footer: running",
            "tools: grep",
            "text: still typing",
        ],
    );
    let none = list(&shown(&rows, ToolCalls::None, &[]).rows);
    assert!(none.contains(&"permission".to_string()) && !none.iter().any(|row| row.starts_with("tools")));
    assert_eq!(
        list(&shown(&rows, ToolCalls::Zen, &[]).rows),
        ["user: one", "footer: end_turn", "text: answer one", "user: two", "footer: end_turn", "text: answer two", "permission", "user: three", "footer: running"],
    );
}

#[test]
fn find_reveals_hidden_replies_never_hidden_calls() {
    let options = Options { tool_calls: ToolCalls::Zen, streaming: Streaming::Live, finding: true, folded: &HashSet::new() };
    let drawn = list(&shown_rows(&thread(), &options, &mut Copies::default()).rows);
    assert!(["text: first look", "text: still typing"].iter().all(|row| drawn.contains(&row.to_string())));
    assert!(!drawn.iter().any(|row| row.starts_with("tools")));
}

#[test]
fn a_filtered_row_is_the_same_while_its_calls_do_not_change() {
    let (rows, mut copies, folded) = (thread(), Copies::default(), HashSet::new());
    let mut draw = || shown_rows(&rows, &Options { tool_calls: ToolCalls::Failed, streaming: Streaming::Live, finding: false, folded: &folded }, &mut copies).rows[3].clone();
    assert!(Rc::ptr_eq(&draw(), &draw()));
}

#[test]
fn a_folded_turn_shows_its_head_and_last_reply_and_a_question_stays() {
    let drawn = shown(&thread(), ToolCalls::All, &[7]);
    assert_eq!(list(&drawn.rows)[6..10], ["user: two", "footer: end_turn", "text: answer two", "user: three"]);
    assert_eq!(drawn.source[8], 10);
    let asked = number(vec![user("ask"), over(1), tools(vec![done("ls")]), text("which?"), question("Which?", Some("This")), text("done")]);
    assert_eq!(list(&shown(&asked, ToolCalls::All, &[1]).rows), ["user: ask", "footer: end_turn", "question", "text: done"]);
}

#[test]
fn a_finished_turn_with_nothing_to_fold_has_a_head_only_with_timing_or_when_stopped() {
    let turn = |reason: &str| show(vec![user("hi"), footer(1, Some(reason)), text("hello"), user("again")], ToolCalls::All);
    assert_eq!(turn("end_turn"), ["user: hi", "text: hello", "user: again"]);
    assert_eq!(turn("error"), ["user: hi", "text: hello", "user: again"]);
    assert_eq!(turn("cancelled"), ["user: hi", "footer: cancelled", "text: hello", "user: again"]);
    assert!(show(vec![user("hi"), over(1), text("hello")], ToolCalls::Zen).contains(&"footer: end_turn".to_string()));
    let Body::Footer(head) = over(1) else { unreachable!() };
    let timed = Body::Footer(Footer { timing: Some(Timing { elapsed: 350, session: 1900 }), ..head });
    assert_eq!(show(vec![user("hi"), timed, text("hello")], ToolCalls::All), ["user: hi", "footer: end_turn", "text: hello"]);
}

#[test]
fn each_streaming_mode_reveals_its_part_of_the_reply() {
    let reply = "Done.\n\n```ts\nconst a = 1;\n```\n\nStill wri";
    assert_eq!(visible_text(reply, Streaming::Live), reply);
    assert_eq!(visible_text(reply, Streaming::Paragraph), "Done.\n\n```ts\nconst a = 1;\n```");
    assert_eq!(visible_text(reply, Streaming::Turn), "");
    let options = Options { tool_calls: ToolCalls::All, streaming: Streaming::Turn, finding: false, folded: &HashSet::new() };
    let drawn = list(&shown_rows(&thread(), &options, &mut Copies::default()).rows);
    assert!(!drawn.contains(&"text: still typing".to_string()) && drawn.contains(&"text: answer two".to_string()));
}

#[test]
fn a_change_of_streaming_during_a_turn_applies_from_the_next_turn() {
    let pin = Pin::default().follow(Some(4), Streaming::Paragraph);
    assert_eq!(pin.mode, Streaming::Paragraph);
    assert_eq!(pin.follow(Some(4), Streaming::Turn).mode, Streaming::Paragraph);
    assert_eq!(pin.follow(Some(9), Streaming::Turn).mode, Streaming::Turn);
}

#[test]
fn the_running_turn_starts_after_its_prompt_or_at_its_start_for_a_woken_turn() {
    let rows = thread();
    assert_eq!((running_from(&rows), running_from(&rows[..12])), (13, 12));
    assert_eq!(running_from(&number(vec![user("one"), over(1), text("a"), Body::Note("woke".into()), footer(4, None)])), 4);
}

#[test]
fn a_thread_opens_at_its_last_prompt_and_steps_by_turns() {
    let rows = thread();
    assert_eq!((opening_row(&rows), opening_row(&number(vec![text("hello")]))), (Some(12), None));
    let starts = turn_starts(&rows);
    assert_eq!(starts, [0, 6, 12]);
    for (top, forward, expected) in [(6, false, Some(0)), (8, false, Some(6)), (0, false, None), (6, true, Some(12)), (12, true, None)] {
        assert_eq!(step_turn(&starts, top, forward), expected);
    }
}

#[test]
fn a_fork_holds_the_prompts_through_the_replys_turn_and_a_running_reply_has_none() {
    let rows = thread();
    let turns: Vec<Option<usize>> = [5, 10, 14, 2].map(|ix| fork_turns(&rows, ix)).into();
    assert_eq!(turns, [Some(1), Some(2), None, None]);
    assert_eq!(fork_turns(&number(vec![text("before any prompt")]), 0), None);
}

#[test]
fn an_error_row_retries_the_last_turns_prompt_once_the_turn_is_over() {
    let failed = || footer(1, Some("error"));
    let begun = || vec![user("one"), failed(), banner("Provider error")];
    let retry = |more: Option<Body>| retry_of(&number(begun().into_iter().chain(more).collect()), 2);
    assert_eq!(retry(None), Some(Retry { prompt: "one".into(), nth: 0, attachments: Vec::new() }));
    assert_eq!(retry(Some(user("two"))), None);
    assert_eq!(retry(Some(footer(3, None))), None);
    let file = "memory://prompt-file".to_string();
    let repeated = number(vec![user("same"), Body::User { text: "same".into(), attachments: vec![file.clone()], seq: None, at: None }, failed(), banner("Provider error")]);
    assert_eq!(retry_of(&repeated, 3), Some(Retry { prompt: "same".into(), nth: 1, attachments: vec![file] }));
    assert_eq!(retry_of(&number(vec![banner("before")]), 0), None);
}

#[test]
fn a_citation_quotes_each_line_and_names_its_row_and_turns() {
    let citation = citation_of("s", &thread(), 10, "answer\n\ntwo");
    assert_eq!(citation, Citation { session: "s".into(), row: 10, turns: 2, text: "answer\n\ntwo".into(), markdown: "> answer\n>\n> two".into() });
}

#[test]
fn a_record_cut_to_fit_names_the_size_it_cut() {
    let cut = format!("{}…[truncated 12.3 MB]", "x".repeat(10));
    assert_eq!(truncation(&json!({"command": "ls", "content": [{"text": cut}]})).as_deref(), Some("12.3 MB"));
    assert_eq!(truncation(&json!({"command": "echo '[truncated 1 MB]'"})), None);
    assert_eq!(truncation(&Value::Null), None);
}

#[test]
fn a_feedback_card_follows_the_last_shown_row_of_its_turn_or_goes_last() {
    let rows = number(vec![prompt("one", 1), over(1), tools(vec![done("ls")]), text("answer one"), prompt("two", 9), text("answer two")]);
    let drawn = shown(&rows, ToolCalls::All, &[1]);
    assert_eq!(list(&drawn.rows), ["user: one", "footer: end_turn", "text: answer one", "user: two", "text: answer two"]);
    assert_eq!(feedback_places(&rows, &drawn, &[1, 9, 4]), (BTreeMap::from([(2, vec![0]), (4, vec![1])]), vec![2]));
}

#[test]
fn a_turn_no_prompt_began_is_named_by_its_turn_start() {
    let rows = number(vec![prompt("one", 1), text("answer one"), trigger(2, 5, Some("end_turn")), text("woke")]);
    assert_eq!(feedback_places(&rows, &shown(&rows, ToolCalls::Zen, &[]), &[5]).0, BTreeMap::from([(2, vec![0])]));
    let live = number(vec![prompt("one", 1), text("answer one"), text("woke"), trigger(2, 5, None)]);
    let drawn = shown(&live, ToolCalls::All, &[]);
    assert_eq!(list(&drawn.rows), ["user: one", "text: answer one", "footer: running", "text: woke"]);
    assert_eq!(feedback_places(&live, &drawn, &[5]).0, BTreeMap::from([(3, vec![0])]));
}

fn page() -> Call {
    Call { kind: "other".into(), input: json!({"title": "Plan", "html": "<h1>Plan</h1>"}), ..done("Page {\"title\":\"Plan\"}") }
}

fn widget(status: &str) -> Call {
    Call {
        kind: "other".into(),
        input: json!({"title": "Release", "elements": [{"type": "text", "text": "Tag it"}]}),
        content: vec![json!({"type": "content", "content": {"type": "text", "text": "{\"widget\":{\"id\":\"w1\",\"title\":\"Release\"}}"}})],
        ..call("WidgetSet {\"title\":\"Release\"}", status)
    }
}

#[test]
fn a_folded_turn_keeps_the_results_the_user_sees() {
    let frame = |app: Option<super::super::mcp_app::McpApp>| Body::Html { html: "<p>frame</p>".into(), app: app.map(Rc::new) };
    let rows = number(vec![
        user("show"),
        over(1),
        tools(vec![done("ls"), page()]),
        frame(Some(Default::default())),
        frame(None),
        Body::Image { mime: "image/png".into(), data: "".into() },
        Body::Report { session: "s".into(), title: "child".into(), text: "done".into() },
        text("shown"),
    ]);
    let mut copies = Copies::default();
    let folded = HashSet::from([1]);
    let mut draw = || shown_rows(&rows, &Options { tool_calls: ToolCalls::All, streaming: Streaming::Live, finding: false, folded: &folded }, &mut copies);
    let first = draw();
    assert_eq!(list(&first.rows), ["user: show", "footer: end_turn", "tools: ", "html", "html", "image", "report: done", "text: shown"]);
    assert_eq!(cards(&first.rows[2]), ["Page {\"title\":\"Plan\"}"]);
    // The same copy while the row does not change, so the card does not draw again.
    assert!(Rc::ptr_eq(&draw().rows[2], &first.rows[2]));
    assert_eq!(list(&shown(&rows, ToolCalls::All, &[]).rows)[2], "tools: ls, Page {\"title\":\"Plan\"}");
}

#[test]
fn every_mode_keeps_the_card_of_a_result_where_it_hides_the_call() {
    for result in [page(), widget("completed")] {
        let title = result.title.clone();
        let rows = number(vec![user("show"), tools(vec![call("cargo", "failed"), result]), text("done")]);
        for (mode, line) in [(ToolCalls::None, "tools: "), (ToolCalls::Zen, "tools: "), (ToolCalls::Failed, "tools: cargo")] {
            let drawn = shown(&rows, mode, &[]).rows;
            assert_eq!(list(&drawn), ["user: show", line, "text: done"]);
            assert_eq!(cards(&drawn[1]), [title.as_str()]);
        }
    }
    // Neither a row with no result nor a widget that was not saved has anything to keep.
    for calls in [done("ls"), widget("failed")] {
        assert_eq!(show(vec![user("ls"), tools(vec![calls]), text("done")], ToolCalls::None), ["user: ls", "text: done"]);
    }
}

#[test]
fn shell_replies_remain_visible_among_folded_calls() {
    let result = Call { id: "user-bash-123".into(), ..done("Bash echo pears") };
    let rows = number(vec![over(0), tools(vec![done("Bash echo apples"), result])]);
    for mode in [ToolCalls::All, ToolCalls::Zen] {
        let drawn = shown(&rows, mode, &[0]).rows;
        assert_eq!(cards(drawn.last().unwrap()), ["Bash echo pears"]);
    }
}

#[test]
fn a_blank_line_ends_a_block_except_inside_a_fence_a_list_or_a_section() {
    assert_eq!(split_blocks("One\n\n```\na\n\nb\n```\n\n- x\n\n- y\n\n  more\n\nTwo"), ["One", "```\na\n\nb\n```", "- x\n\n- y\n\n  more", "Two"]);
    let section = "<details>\n<summary>Log</summary>\n\nline 1\n\nline 2\n\n</details>";
    assert_eq!(split_blocks(&format!("Intro\n\n{section}\n\nAfter")), ["Intro", section, "After"]);
    assert_eq!(split_blocks("Done\n\nStill wri"), ["Done", "Still wri"]);
}
