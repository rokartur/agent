use super::*;
use crate::tools::ask;
use std::cell::RefCell;

#[cfg(target_os = "macos")]
pub(super) const CIRCLE: &str = "⏺";
#[cfg(not(target_os = "macos"))]
pub(super) const CIRCLE: &str = "●";

pub(super) fn update_todos_lines(tasks: &[Task], width: usize) -> Vec<Line> {
    let mut lines = vec![vec![span(CIRCLE, OK), span(" Update Todos", TOOL_NAME)]];
    for (index, task) in tasks.iter().enumerate() {
        let gutter = if index == 0 { "  ⎿ " } else { "    " };
        let mut row = vec![span(gutter, MUTED)];
        row.extend(todo_spans(task.status, &task.subject));
        lines.push(truncate(&row, width));
    }
    lines
}

pub(super) fn edits_todos(name: &str, input: &Value) -> bool {
    name == "Todo" && !matches!(input["action"].as_str(), Some("list" | "get"))
}

/// The tool call glyphs: `✓` done with its text struck through, `•` in progress and bold, `○` pending and dim.
pub(super) fn todo_spans(status: Status, text: &str) -> Line {
    match status {
        Status::Completed | Status::Deleted => vec![span("✓ ", OK), span(text, Style { strikethrough: true, ..DIM })],
        Status::InProgress => vec![span(format!("• {text}"), Style { bold: true, ..BRIGHT })],
        Status::Pending => vec![span("○ ", DIM), span(text, PLAIN)],
    }
}

pub(super) fn todo_style(status: Status) -> Style {
    match status {
        Status::InProgress => BRIGHT,
        Status::Completed | Status::Deleted => DIM,
        Status::Pending => PLAIN,
    }
}

/// A prompt: `❯ ` and the text, later rows indented under it. Both leads carry PROMPT_LEAD, which copying a selection reads.
pub(super) fn prompt_rows(text: &str, style: Style, width: usize) -> Vec<Line> {
    let mut rows = wrap(&[span(text, style)], width, &vec![span("  ", PROMPT_LEAD)]);
    rows[0][0] = span("❯ ", PROMPT_LEAD);
    rows
}

#[cfg(test)]
pub(super) fn render_item(item: &Item, width: usize, expanded: bool, thinking_shown: bool, cwd: &Path) -> Vec<Line> {
    render_item_opts(item, width, expanded, thinking_shown, true, cwd)
}

pub(super) fn render_item_opts(item: &Item, width: usize, expanded: bool, thinking_shown: bool, inline_diffs: bool, cwd: &Path) -> Vec<Line> {
    match item {
        Item::Lines(lines) => lines.clone(),
        Item::System { tone: Tone::Detail, .. } if !expanded => Vec::new(),
        Item::System { source, text, tone } => {
            let (icon, style) = match tone {
                Tone::Info | Tone::Detail => ("ℹ", SYSTEM),
                Tone::Updated => ("✓", UPDATED),
                Tone::Warn => ("!", WARN),
                Tone::Error => ("✗", ERROR),
            };
            system_lines(icon, source, text, style, width)
        }
        Item::EditHooks(runs) => edit_hooks_lines(runs, width, expanded),
        Item::Subagent(run) => subagent_done_lines(run, width),
        Item::Error(text) => system_lines("✗", "error", text, ERROR, width),
        Item::Peer { source, text } => peer_lines(source, text, width, expanded),
        Item::User(text) => prompt_rows(text, BRIGHT, width).into_iter().map(|row| band(row, width)).collect(),
        Item::Images(tags) => tags.iter().map(|tag| image_row(tag, cwd)).collect(),
        Item::Assistant { text, thinking } => {
            let mut lines = thinking_lines(thinking, width, thinking_shown);
            if !lines.is_empty() && !text.trim().is_empty() {
                lines.push(Vec::new());
            }
            // Claude Code's `⏺ ` lead on the first line, 2-space hanging indent on subsequent lines.
            let mut first_bullet = true;
            for mut line in markdown::render(&crate::agent::without_reminders(text), width.saturating_sub(1)) {
                if first_bullet && !line.is_empty() {
                    if line.first().is_some_and(|s| s.text == " ") {
                        line[0] = span(format!("{CIRCLE} "), BRIGHT);
                    } else {
                        line.insert(0, span(format!("{CIRCLE} "), BRIGHT));
                    }
                    first_bullet = false;
                    lines.push(line);
                } else {
                    let mut indented = vec![span(" ", PLAIN)];
                    indented.extend(line);
                    lines.push(indented);
                }
            }
            lines
        }
        Item::Tool { name, input, result, progress, calls, .. } => {
            let mut lines = render_tool_opts(name, input, result.as_ref(), width, expanded, inline_diffs, cwd);
            // A script's calls go between its code and its result.
            let lead = span("  ⎿ ", MUTED).text;
            let at = lines.iter().position(|line| line.first().is_some_and(|first| first.text == lead)).unwrap_or(lines.len());
            let rows = calls.iter().flat_map(|call| render_item_opts(call, width.saturating_sub(2), expanded, thinking_shown, inline_diffs, cwd)).map(|row| [vec![span("  ", PLAIN)], row].concat());
            lines.splice(at..at, rows);
            if let Some(progress) = progress.as_ref().filter(|_| result.is_none()) {
                for (index, row) in progress.lines().enumerate() {
                    let lead = if index == 0 { "  ⎿ " } else { "    " };
                    lines.push(truncate(&vec![span(lead, MUTED), span(row, MUTED)], width));
                }
            }
            lines
        }
        Item::Todos(tasks) => update_todos_lines(tasks, width),
        Item::Done { took, usage, total } => {
            let stats = format!(" · ↑{} ↓{} · total {}", tokens(usage.input), tokens(usage.output), duration(*total));
            // transcript_tail redraws this glyph per the working_animation setting.
            vec![vec![done_mark("flower", DONE_FLASH), span(format!(" Worked for {}", duration(*took)), MUTED), span(stats, DIM)]]
        }
    }
}

/// The last thinking drawn, up to its last line break, and those lines wrapped.
#[derive(Default)]
struct Wrapped {
    width: usize,
    text: String,
    rows: Vec<Line>,
}

// Every frame of a stream draws the whole reply again: only the thinking after its last line break is wrapped again
// (50 KB of it take 9 ms from the start).
thread_local! {
    static WRAPPED: RefCell<Wrapped> = RefCell::default();
}

/// Drops the remembered rows, which were measured in the glyph mode they were drawn in.
pub(super) fn forget_thinking() {
    WRAPPED.take();
}

/// `∴` and the thinking, cut to PREVIEW_LINES rows unless `full`.
pub(super) fn thinking_lines(thinking: &str, width: usize, full: bool) -> Vec<Line> {
    let whole = span(thinking.trim(), MUTED.italic());
    // Trimmed again: `span` drops control characters, which can leave a line break last.
    let text = whole.text.trim_end();
    if text.is_empty() {
        return Vec::new();
    }
    let wrap_part = |part: &str| wrap(&[whole.with_text(part.into())], width, &vec![span("  ", PLAIN)]);
    let (complete, last_line) = text.split_at(text.rfind('\n').map_or(0, |newline| newline + 1));
    WRAPPED.with_borrow_mut(|wrapped| {
        if wrapped.width != width || !complete.starts_with(&wrapped.text) {
            *wrapped = Wrapped { width, ..Wrapped::default() };
        }
        let new = &complete[wrapped.text.len()..];
        if !new.is_empty() {
            wrapped.rows.extend(wrap_part(new));
            wrapped.text.push_str(new);
        }
        let last_rows = wrap_part(last_line);
        let total = wrapped.rows.len() + last_rows.len();
        let shown = if full { total } else { total.min(PREVIEW_LINES) };
        let mut rows: Vec<Line> = wrapped.rows.iter().cloned().chain(last_rows).take(shown).collect();
        rows[0][0] = span("∴ ", MUTED);
        if total > shown {
            rows.push(more_lines(total - shown));
        }
        rows
    })
}

fn peer_lines(source: &str, text: &str, width: usize, expanded: bool) -> Vec<Line> {
    let body = markdown::render(text, width.saturating_sub(2));
    let head = vec![span("ℹ ", SYSTEM), span(format!("{source}:"), SYSTEM)];
    if !expanded {
        return vec![truncate(&[head, vec![span(format!(" {} lines · ctrl+o", body.len()), MUTED)]].concat(), width)];
    }
    let mut lines = vec![head];
    lines.extend(body.into_iter().map(|row| [vec![span("  ", PLAIN)], row].concat()));
    lines
}

fn more_lines(hidden: usize) -> Line {
    vec![span(format!("    … +{hidden} lines (ctrl+o to expand)"), MUTED)]
}

pub(super) fn image_row(tag: &str, cwd: &Path) -> Line {
    let Some((name, path)) = tag.split_once("] ") else { return vec![span("  ⎿ ", MUTED), span(tag, PLAIN)] };
    let mut path_span = span(format!(" {path}"), MUTED);
    if let Some(uri) = super::file_links::resolve_to_uri(path, cwd, None, None) {
        path_span.link = Some(uri);
        path_span.link_id = Some(super::render::next_link_id());
    }
    vec![span("  ⎿ ", MUTED), span(format!("{name}]"), PLAIN), path_span]
}

pub(super) fn system_lines(icon: &str, source: &str, text: &str, style: Style, width: usize) -> Vec<Line> {
    let hang = vec![span("  ", PLAIN)];
    let mut lines = Vec::new();
    let first_line = if style == ERROR || style == UPDATED { style } else { NOTICE_TEXT };
    for (index, line) in text.lines().enumerate() {
        let spans = if index == 0 {
            vec![span(icon, style), span(" ", PLAIN), span(format!("{source}:"), style), span(" ", PLAIN), span(line, first_line)]
        } else if let Some((label, description)) = line.split_once('\t') {
            // A `label\tdescription` row wraps its description under the description column.
            let column = vec![span(" ".repeat(3 + render::width(label)), PLAIN)];
            let mut rows = wrap(&[span(description, TOOL_ARGS)], width, &column);
            rows[0][0] = span(format!("  {label} "), TOOL_ARGS);
            lines.extend(rows);
            continue;
        } else {
            vec![span(line, TOOL_ARGS)]
        };
        lines.extend(wrap(&spans, width, &hang));
    }
    // Wrapped rows hang under the source; the icon row starts at column 0 like a tool row.
    if let Some(first) = lines.first_mut() {
        first.remove(0);
    }
    lines
}

/// Collapsed: how many ran and failed. Expanded: each command, with the output of the ones that failed.
pub(super) fn edit_hooks_lines(runs: &[(String, Option<String>)], width: usize, expanded: bool) -> Vec<Line> {
    let failed = runs.iter().filter(|(_, failure)| failure.is_some()).count();
    let mut summary = format!("{} ran", runs.len());
    if failed > 0 {
        summary += &format!(", {failed} failed");
        if !expanded {
            summary += " (ctrl+o to expand)";
        }
    }
    let (icon, style) = if failed > 0 { ("✗", ERROR) } else { ("ℹ", SYSTEM) };
    let mut lines = system_lines(icon, "edit-hooks", &summary, style, width);
    if !expanded {
        return lines;
    }
    for (label, failure) in runs {
        let mark = if failure.is_some() { span("✗ ", ERROR) } else { span("✓ ", OK) };
        lines.extend(wrap(&[mark, span(label, TOOL_ARGS)], width, &vec![span("  ", PLAIN)]));
        for line in failure.iter().flat_map(|output| output.lines()) {
            lines.extend(wrap(&[span(line, TOOL_ARGS)], width, &vec![span("    ", PLAIN)]));
        }
    }
    lines
}

pub(super) fn subagent_stats(calls: u64, elapsed: &str, tokens: Usage) -> String {
    let plural = if calls == 1 { "" } else { "s" };
    let mut stats = format!(" · {calls} tool{plural} · {elapsed}");
    if tokens != Usage::default() {
        stats += &format!(" · {}", usage::brief(tokens));
    }
    stats
}

pub(super) fn subagent_done_lines(run: &Run, width: usize) -> Vec<Line> {
    let elapsed = duration(run.elapsed());
    let private = run.private_notice();
    let state = run.state.lock().unwrap();
    let stats = subagent_stats(state.tool_calls, &elapsed, state.usage);
    let (icon, icon_style) = if matches!(state.result, Some(Err(_))) { ("✗", ERROR) } else { ("✓", OK) };
    let mut spans = vec![span(icon, icon_style), span(" ", PLAIN), span(&run.id, SYSTEM), span(" ", PLAIN), span(&run.label, TOOL_NAME), span(stats, TOOL_ARGS)];
    if let Some(Err(error)) = &state.result {
        spans.extend([span(" · ", TOOL_ARGS), span(error, ERROR)]);
    }
    if let Some(notice) = private {
        spans.extend([span(" · ", TOOL_ARGS), span(notice, MUTED)]);
    }
    let mut lines = wrap(&spans, width, &vec![span("  ", PLAIN)]);
    lines[0].remove(0);
    lines
}

/// Compact inline diff row cap under collapsed Edit/ReplaceLines/InsertLines calls.
const INLINE_DIFF_LINES: usize = 14;

#[cfg(test)]
pub(super) fn render_tool(name: &str, input: &Value, result: Option<&(String, bool)>, width: usize, expanded: bool, cwd: &Path) -> Vec<Line> {
    render_tool_opts(name, input, result, width, expanded, true, cwd)
}

fn render_tool_opts(name: &str, input: &Value, result: Option<&(String, bool)>, width: usize, expanded: bool, inline_diffs: bool, cwd: &Path) -> Vec<Line> {
    // The list itself replaces this row once the call ends; see show_todos.
    if result.is_none() && edits_todos(name, input) {
        return vec![vec![span(CIRCLE, CLAUDE), span(" Update Todos", TOOL_NAME)]];
    }
    // The question panel shows the call until it ends.
    if result.is_none() && name == "AskUserQuestion" {
        return Vec::new();
    }
    let edits_lines = matches!(name, "ReplaceLines" | "Edit" | "InsertLines");
    // Collapsed, a multi-line success shows its first rows; one line fits the header, an edit has its diff stat, a failure its last line.
    let multi_line = result.is_some_and(|(output, is_error)| !is_error && output.lines().filter(|line| !line.trim().is_empty()).nth(1).is_some());
    let preview = !expanded && multi_line && !edits_lines && skill_name(name, input).is_none();
    let (icon, icon_style) = match result {
        None => (CIRCLE, CLAUDE),
        Some((_, false)) => (CIRCLE, OK),
        Some((_, true)) => (CIRCLE, ERROR),
    };
    if let Some((output, _)) = result.filter(|_| name == "AskUserQuestion") {
        if let Some(answers) = ask::answered(input, output) {
            let rows = answers.iter().map(|(question, answer)| format!("{question} → {answer}")).collect();
            return question_lines("Answered the agent's questions:", rows, width);
        }
        if output.starts_with(ask::REJECTED) {
            return question_lines("Declined to answer the agent's questions:", asked(input), width);
        }
    }
    let header = match skill_name(name, input) {
        Some(skill) => {
            let hint = if expanded { "" } else { " (ctrl+o to expand)" };
            vec![span(icon, icon_style), span(" Skill", TOOL_NAME), span(format!("({skill})"), TOOL_ARGS), span(hint, DIM)]
        }
        None => {
            let (tool, server) = match mcp_tool(name) {
                Some((server, tool)) => (tool, Some(server)),
                None => (name.to_string(), None),
            };
            let mut header = vec![span(icon, icon_style), span(format!(" {tool}"), TOOL_NAME)];
            if matches!(name, "WebFetch" | "WebSearch" | "GetSearchContent") {
                header.push(span(" local", DIM));
            }
            let args = tool_args(name, input, cwd);
            if !args.is_empty() {
                let mut arg_span = span(format!("({args})"), TOOL_ARGS);
                if matches!(name, "Read" | "Write" | "Edit" | "ReplaceLines" | "InsertLines")
                    && let Some(file_path) = input["file_path"].as_str().filter(|p| !p.is_empty())
                {
                    arg_span.link = super::file_links::resolve_to_uri(file_path, cwd, None, None);
                    if arg_span.link.is_some() {
                        arg_span.link_id = Some(super::render::next_link_id());
                    }
                }
                header.push(arg_span);
            }
            if let Some(server) = server {
                header.push(span(format!(" MCP: {server}"), DIM));
            }
            // The diff comes first; an LSP report or a truncation note follows after a blank line.
            if let Some((output, false)) = result
                && edits_lines
            {
                header.push(span(" ", PLAIN));
                header.extend(diff_stat(output.split("\n\n").next().unwrap_or_default()));
            } else if !expanded && !preview {
                header.extend(result_note(result));
            }
            header
        }
    };
    if !expanded {
        let mut lines = vec![truncate(&header, width)];
        if inline_diffs
            && edits_lines
            && let Some((output, false)) = result
        {
            let diff = output.split("\n\n").next().unwrap_or_default().replace("\r\n", "\n").replace('\r', "");
            if diff.lines().any(|line| line.starts_with('+') || line.starts_with('-')) {
                lines.extend(output_lines(&diff, TOOL_ARGS, true, INLINE_DIFF_LINES, width));
                return lines;
            }
        }
        if let Some((output, _)) = result.filter(|_| preview) {
            lines.extend(output_lines(output.trim_matches('\n'), TOOL_ARGS, false, PREVIEW_LINES, width));
        }
        return lines;
    }
    let mut lines = vec![header];
    if name == "Code" {
        let rest: Vec<&str> = input["code"].as_str().unwrap_or_default().lines().skip_while(|line| line.trim().is_empty()).skip(1).collect();
        for line in rest.iter().take(TOOL_OUTPUT_LINES) {
            lines.push(truncate(&vec![span(format!("  {}", line.replace('\t', "    ")), TOOL_ARGS)], width));
        }
        if rest.len() > TOOL_OUTPUT_LINES {
            lines.push(vec![span(format!("  … {} more lines", rest.len() - TOOL_OUTPUT_LINES), MUTED)]);
        }
    }
    let Some((output, is_error)) = result else { return lines };
    let style = if *is_error { ERROR } else { TOOL_ARGS };
    lines.extend(output_lines(output, style, !is_error && edits_lines, TOOL_OUTPUT_LINES, width));
    lines
}

/// The first `limit` rows of a tool's output under Claude Code's `  ⎿ `, then how many more there are.
fn output_lines(output: &str, style: Style, is_diff: bool, limit: usize, width: usize) -> Vec<Line> {
    let pretty = serde_json::from_str::<Value>(output).ok().filter(|v| v.is_object() || v.is_array()).and_then(|v| serde_json::to_string_pretty(&v).ok());
    let output = pretty.as_deref().unwrap_or(output);
    let mut lines = Vec::new();
    for (index, line) in output.lines().take(limit).map(|line| line.trim_end_matches('\r').replace('\t', "    ")).enumerate() {
        let lead = if index == 0 { "  ⎿ " } else { "    " };
        let style = if is_diff && line.starts_with("@@") {
            MUTED
        } else {
            match line.chars().next() {
                Some('+') if is_diff => OK.on(22),
                Some('-') if is_diff => ERROR.on(52),
                _ => style,
            }
        };
        lines.push(truncate(&vec![span(lead, MUTED), span(line, style)], width));
    }
    let hidden = output.lines().count().saturating_sub(limit);
    if hidden > 0 && limit < TOOL_OUTPUT_LINES {
        lines.push(more_lines(hidden));
    } else if hidden > 0 {
        lines.push(vec![span(format!("    … +{hidden} lines"), MUTED)]);
    }
    lines
}

/// What a collapsed call says about its result: an error's last line, a one-line result itself, or how many lines came back.
pub(super) fn result_note(result: Option<&(String, bool)>) -> Line {
    let Some((output, is_error)) = result else { return Line::new() };
    if *is_error {
        let Some(last) = output.lines().rfind(|line| !line.trim().is_empty()) else { return Line::new() };
        return vec![span(" · ", DIM), span(last.trim(), ERROR)];
    }
    let mut lines = output.lines().filter(|line| !line.trim().is_empty());
    match (lines.next(), lines.count()) {
        (None, _) => Line::new(),
        (Some(only), 0) => vec![span(format!(" · {}", only.trim()), DIM)],
        (Some(_), rest) => vec![span(format!(" · {} lines", rest + 1), DIM)],
    }
}

/// " · 4s" for a call that has run a second or longer; shorter calls would only flash it.
pub(super) fn running_seconds(started: Option<Instant>) -> Line {
    match started.map(|started| started.elapsed()) {
        Some(elapsed) if elapsed >= Duration::from_secs(1) => vec![span(format!(" · {}", duration(elapsed)), DIM)],
        _ => Line::new(),
    }
}

/// Claude Code's rows for a question call: what happened, then a row per question under a hook.
fn question_lines(title: &str, questions: Vec<String>, width: usize) -> Vec<Line> {
    let mut lines = wrap(&[span(title, PLAIN)], width, &vec![span("  ", PLAIN)]);
    lines[0].splice(..1, [span(CIRCLE, MUTED), span(" ", PLAIN)]);
    for (index, question) in questions.iter().enumerate() {
        let mut rows = wrap(&[span(format!("· {question}"), MUTED)], width, &vec![span("     ", PLAIN)]);
        if index == 0 {
            rows[0][0] = span("  ⎿  ", MUTED);
        }
        lines.extend(rows);
    }
    lines
}

/// Each question with its options, as in `Which db? (pg / sqlite)`.
fn asked(input: &Value) -> Vec<String> {
    let mut rows = Vec::new();
    for question in input["questions"].as_array().into_iter().flatten() {
        let labels: Vec<&str> = question["options"].as_array().into_iter().flatten().filter_map(|option| option["label"].as_str()).collect();
        rows.push(format!("{} ({})", question["question"].as_str().unwrap_or_default(), labels.join(" / ")));
    }
    rows
}

/// `mcp__vexdock__get_service` as (`vexdock`, `GetService`).
pub(super) fn mcp_tool(name: &str) -> Option<(&str, String)> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    let pascal = tool.split(['_', '-']).map(|word| {
        let mut chars = word.chars();
        chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
    });
    Some((server, pascal.collect()))
}

pub(super) fn skill_name(name: &str, input: &Value) -> Option<String> {
    let path = Path::new(input["file_path"].as_str()?);
    if name != "Read" || path.file_name()? != "SKILL.md" {
        return None;
    }
    Some(path.parent()?.file_name()?.to_string_lossy().into_owned())
}

pub(super) fn tool_args(name: &str, input: &Value, cwd: &Path) -> String {
    let field = |key: &str| input[key].as_str().unwrap_or_default().to_string();
    let relative = |path: &str| match Path::new(path).strip_prefix(cwd) {
        Ok(rest) if rest.as_os_str().is_empty() => ".".to_string(),
        Ok(rest) => rest.display().to_string(),
        Err(_) => path.to_string(),
    };
    match name {
        "Bash" => {
            let command = field("command").lines().next().unwrap_or_default().to_string();
            match input["timeout"].as_f64() {
                Some(ms) if ms > 0.0 => format!("{command} (timeout {ms} ms)"),
                _ => command,
            }
        }
        "Read" => {
            if let Some(paths) = input["paths"].as_array() {
                return paths.iter().filter_map(|entry| entry.as_str().or(entry["file_path"].as_str())).map(relative).collect::<Vec<_>>().join(", ");
            }
            let mut text = relative(&field("file_path"));
            if let Some(offset) = input["offset"].as_u64().map(|n| n.to_string()).or(input["offset"].as_str().map(String::from)) {
                text.push_str(&format!(" from {offset}"));
            }
            if let Some(limit) = input["limit"].as_u64() {
                text.push_str(&format!(" ({limit} lines)"));
            }
            text
        }
        // Anchors mean nothing to the user; render_tool adds the +/- line counts instead.
        "Write" | "ReplaceLines" | "Edit" | "InsertLines" => relative(&field("file_path")),
        "Page" => field("title"),
        "Code" => field("code").lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().to_string(),
        "Grep" => match input["path"].as_str() {
            Some(path) => format!("{} in {}", field("pattern"), relative(path)),
            None => field("pattern"),
        },
        _ => match input {
            Value::Object(map) => map.iter().map(|(k, v)| format!("{k}: {}", plain_json(v))).collect::<Vec<_>>().join(" · "),
            _ => plain_json(input),
        },
    }
}

/// JSON for a one-line header: strings unquoted, objects as `key: value`.
pub(super) fn plain_json(value: &Value) -> String {
    match value {
        Value::String(s) => s.lines().next().unwrap_or_default().to_string(),
        Value::Array(items) => format!("[{}]", items.iter().map(plain_json).collect::<Vec<_>>().join(", ")),
        Value::Object(map) => format!("{{{}}}", map.iter().map(|(k, v)| format!("{k}: {}", plain_json(v))).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

/// The entries the collapsed transcript folds into one summary row, per run, by index.
/// An item not `drawn` (a hidden detail, an empty reply) neither folds nor splits a run. A question and anything
/// not a call split it. "run" folds two or more finished calls in a row; "turn" folds everything a turn did before
/// its last reply, running and failed calls too, from the first item on, so rows do not appear and then vanish.
pub(super) fn folded_runs(items: &[(&Item, bool)], mode: &str) -> Vec<Vec<usize>> {
    let turn = mode == "turn";
    let mut foldable = vec![false; items.len()];
    let mut answer_below = false;
    for (index, (item, _)) in items.iter().enumerate().rev() {
        foldable[index] = match item {
            Item::User(_) => {
                answer_below = false;
                false
            }
            Item::Tool { name, .. } if name == "AskUserQuestion" => false,
            Item::Tool { result: Some((_, false)), .. } => true,
            Item::Tool { .. } => turn,
            Item::Assistant { text, .. } if turn => {
                let answer = !answer_below && !text.trim().is_empty();
                answer_below |= answer;
                !answer
            }
            _ => false,
        };
    }
    let shortest = if turn { 1 } else { 2 };
    let mut runs = Vec::new();
    let mut run = Vec::new();
    for (index, (_, drawn)) in items.iter().enumerate() {
        if !drawn {
            continue;
        }
        if foldable[index] {
            run.push(index);
            continue;
        }
        if run.len() >= shortest {
            runs.push(std::mem::take(&mut run));
        }
        run.clear();
    }
    if run.len() >= shortest {
        runs.push(run);
    }
    runs
}

/// How the turn of a run folded by "turn" stands; `Ended` holds the turn's Done item when it has one.
pub(super) enum TurnState<'a> {
    /// The live status row and its time and tokens.
    Running((Line, String)),
    Ended(Option<&'a Item>),
}

/// What a folded run did, in the order it first did it: `✓ Read 4 files, edited 2 files · ctrl+o`, or with a turn
/// the live status `✦ Bash cargo test · read 4 files · 12s · ↓ 3k tokens · ctrl+o` and once it ends `✓ Worked for 41s · read 4 files, 1 failed · ↑18k ↓1.2k · ctrl+o`.
pub(super) fn folded_summary<'a>(items: impl Iterator<Item = &'a Item>, turn: Option<TurnState>, width: usize) -> Line {
    let mut counts: Vec<(&str, &str, usize)> = Vec::new();
    let mut edited = Vec::new();
    let mut failed = 0;
    for item in items {
        let Item::Tool { name, input, result, .. } = item else { continue };
        failed += usize::from(matches!(result, Some((_, true))));
        let (verb, noun, n) = match name.as_str() {
            "Read" => ("read", "file", input["paths"].as_array().map_or(1, Vec::len)),
            "Grep" => ("searched", "pattern", 1),
            "Bash" => ("ran", "command", 1),
            "Code" => ("ran", "script", 1),
            "Edit" | "ReplaceLines" | "InsertLines" | "Write" => {
                let path = input["file_path"].as_str();
                let new = !edited.contains(&path);
                edited.push(path);
                ("edited", "file", usize::from(new))
            }
            _ => ("called", "other tool", 1),
        };
        match counts.iter_mut().find(|(v, o, _)| (*v, *o) == (verb, noun)) {
            Some(count) => count.2 += n,
            None => counts.push((verb, noun, n)),
        }
    }
    let mut parts: Vec<String> = counts.iter().map(|(verb, noun, n)| format!("{verb} {n} {noun}{}", if *n == 1 { "" } else { "s" })).collect();
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    let mut text = parts.join(", ");
    let mut stats = String::new();
    let icon = span(CIRCLE, OK);
    match turn {
        None => {
            if let Some(first) = text.get(..1) {
                text.replace_range(..1, &first.to_uppercase());
            }
        }
        Some(state) => {
            let label = match state {
                TurnState::Running((mut row, live_stats)) => {
                    let done = if text.is_empty() { String::new() } else { format!(" · {text}") };
                    row.push(span(format!("{done} · {live_stats} · ctrl+o"), DIM));
                    return truncate(&row, width);
                }
                TurnState::Ended(Some(Item::Done { took, usage, .. })) => {
                    stats = format!(" · ↑{} ↓{}", tokens(usage.input), tokens(usage.output));
                    format!("Worked for {}", duration(*took))
                }
                TurnState::Ended(_) => "Worked".to_string(),
            };
            text = if text.is_empty() { label } else { format!("{label} · {text}") };
        }
    }
    truncate(&vec![icon, span(format!(" {text}"), TOOL_NAME), span(format!("{stats} · ctrl+o"), DIM)], width)
}

/// Consecutive items of the same run render without a blank line between them, and image tags stay under their prompt.
pub(super) fn blank_between(item: &Item, below: &Item) -> bool {
    let run = transcript_run(item);
    !matches!(below, Item::Images(_)) && (run.is_none() || run != transcript_run(below))
}

pub(super) fn transcript_run(item: &Item) -> Option<&'static str> {
    match item {
        Item::Tool { .. } | Item::Todos(_) => Some("tool"),
        Item::System { .. } | Item::Peer { .. } | Item::EditHooks(_) | Item::Subagent(_) | Item::Error(_) => Some("log"),
        _ => None,
    }
}

/// Transcript items for a resumed session.
pub(super) fn history_items(messages: &[Value]) -> Vec<Item> {
    let mut items = Vec::new();
    for message in messages {
        for block in message["content"].as_array().into_iter().flatten() {
            match (message["role"].as_str(), block["type"].as_str()) {
                (Some("user"), Some("text")) => {
                    let text = block["text"].as_str().unwrap_or_default();
                    items.push(match crate::agent::harness_source(text) {
                        // The hook report shows whole; the rest were one-line follow-ups.
                        Some("edit-hooks") => {
                            let (source, text) = notice_source(text);
                            Item::System { source: source.into(), text: text.into(), tone: notice_tone(text) }
                        }
                        Some("peer") if let Some(item) = peer_notice(text) => item,
                        Some(source) => Item::System { source: source.into(), text: text.lines().next().unwrap_or_default().into(), tone: Tone::Info },
                        None => Item::User(skill_command(text).unwrap_or_else(|| text.to_string())),
                    });
                }
                (Some("assistant"), Some("text")) => items.push(Item::Assistant { text: block["text"].as_str().unwrap_or_default().to_string(), thinking: String::new() }),
                (Some("assistant"), Some("tool_use")) => items.push(Item::Tool {
                    id: block["id"].as_str().unwrap_or_default().to_string(),
                    name: block["name"].as_str().unwrap_or_default().to_string(),
                    input: block["input"].clone(),
                    result: None,
                    progress: None,
                    started: None,
                    calls: Vec::new(),
                }),
                (Some("user"), Some("tool_result")) => {
                    let id = block["tool_use_id"].as_str().unwrap_or_default();
                    let result = (crate::acp::result_text(&block["content"]), block["is_error"].as_bool().unwrap_or(false));
                    for item in items.iter_mut().rev() {
                        if let Item::Tool { id: tool_id, result: slot, .. } = item
                            && tool_id == id
                        {
                            *slot = Some(result);
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    items
}

/// Undoes `prompt::expand_skill` for display. Arguments the skill body consumed are not recoverable.
fn skill_command(text: &str) -> Option<String> {
    let (name, _) = text.strip_prefix("<skill name=\"")?.split_once('"')?;
    let (_, after) = text.rsplit_once("</skill>")?;
    let args = after.strip_prefix("\n\nARGUMENTS: ").unwrap_or(after).trim();
    Some(if args.is_empty() { format!("/skill:{name}") } else { format!("/skill:{name} {args}") })
}
