//! What an agent did: the line of its calls, each call's input, changes and output, and the same beside the answers of
//! an approval (`ToolsRow` in `thread-view.tsx`, `tool-preview.tsx`, `recorded-diff.tsx`, `push-hooks*.ts*`).

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, Div, ElementId, SharedString, Window, div, px};
use serde_json::Value;

use super::controls::{disclosure, plain_button};
use super::prose::plain;
use super::rows::{Call, DiffLine, Row, diff_lines, output_diff};
use super::shown::{is_shell_result, truncation};
use super::transcript::{Act, Transcript};
use crate::look::{fade, look, mono_family, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::sideways::Sideways;
use crate::ui::nav::DiffRequest;

/// The last lines of an output a call shows.
const OUTPUT_TAIL: usize = 40;
/// The lines of a change under a closed call, as the terminal's `inline_diffs`.
const INLINE_DIFF_LINES: usize = 14;

pub fn kind_icon(kind: &str) -> &'static str {
    match kind {
        "read" => "file-text",
        "edit" => "replace",
        "delete" => "delete",
        "move" => "arrow-right",
        "search" => "search",
        "execute" => "square-terminal",
        "fetch" => "globe",
        "think" => "bot",
        _ => "settings-2",
    }
}

/// A change a call recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub path: Option<String>,
    pub old: Option<String>,
    pub new: Option<String>,
}

pub fn changes(content: &[Value]) -> impl Iterator<Item = Change> {
    let text = |value: &Value| value.as_str().map(str::to_string);
    content.iter().filter(|item| item["type"] == "diff").map(move |item| Change { path: text(&item["path"]), old: text(&item["oldText"]), new: text(&item["newText"]) })
}

fn content_text(call: &Call) -> String {
    call.content.iter().filter(|item| item["type"] == "content").filter_map(|item| item["content"]["text"].as_str()).collect()
}

/// The change in the answer of an edit in Agent's CLI, whose window gets no copy of the file, with its lines.
fn edit_output(call: &Call) -> Option<(Change, Vec<DiffLine>)> {
    if call.kind != "edit" {
        return None;
    }
    let lines = output_diff(&content_text(call));
    let side = |left: char| lines.iter().filter(|(mark, _)| *mark != left).map(|(_, line)| line.as_str()).collect::<Vec<_>>().join("\n");
    let change = Change { path: call.input["file_path"].as_str().map(str::to_string), old: Some(side('+')), new: Some(side('-')) };
    (!lines.is_empty()).then_some((change, lines))
}

/// What a call was given, as its detail shows it: a command, a notebook's cell or the JSON of the rest.
fn input_of(call: &Call) -> Option<String> {
    if let Some(command) = call.input["command"].as_str() {
        return Some(format!("$ {command}"));
    }
    if call.kind == "edit" {
        return call.input["new_source"].as_str().map(str::to_string);
    }
    if call.input.is_null() { None } else { serde_json::to_string_pretty(&call.input).ok() }
}

/// The end of a call's output, whose first line says when more came before it; None for a call that has only begun.
fn output_tail(call: &Call) -> Option<String> {
    let output = content_text(call);
    let mut lines: Vec<&str> = output.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let tail = lines[lines.len().saturating_sub(OUTPUT_TAIL)..].join("\n");
    if tail.is_empty() || call.is_running() && lines.len() == 1 {
        return None;
    }
    Some(if lines.len() > OUTPUT_TAIL { format!("…\n{tail}") } else { tail })
}

fn exit_code(call: &Call) -> Option<&Value> {
    [&call.output["exit_code"], &call.output["exitCode"]].into_iter().find(|code| !code.is_null()).filter(|code| code.is_number())
}

/// How long a call runs and the newest line it said.
fn progress(call: &Call, now: u64) -> String {
    let said = call.content.last().and_then(|block| block["content"]["text"].as_str()).and_then(|text| text.trim_end().split('\n').next_back()).unwrap_or_default();
    match call.started {
        Some(started) if said.is_empty() => format!("{}s", now.saturating_sub(started) / 1000),
        Some(started) => format!("{}s · {said}", now.saturating_sub(started) / 1000),
        None => said.into(),
    }
}

/// The line over a row of calls.
fn summary(calls: &[Rc<Call>]) -> String {
    let failed = calls.iter().filter(|call| call.failed()).count();
    let count = if calls.len() == 1 { "1 tool call".to_string() } else { format!("{} tool calls", calls.len()) };
    let last = calls.last().map_or("", |call| &call.title);
    if failed > 0 { format!("{count}, {failed} failed: {last}") } else { format!("{count}: {last}") }
}

/// `Code`: output and commands, wrapped as they are.
pub fn code(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 16.).data("tag", "pre").min_w_0().overflow_hidden().rounded(radius::MD).bg(look(cx).surface_muted).p(px(8.)).font_family(mono_family(cx)).child(plain(words))
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A file a call changed. The change is in the record, so a file removed since still shows its last known one. `limit`
/// lines show before "+N lines", which `more` opens.
pub fn diff_preview(id: impl Into<ElementId>, path: Option<&str>, lines: &[DiffLine], open: Option<Click>, limit: Option<(usize, Click)>, cx: &App) -> AnyElement {
    let look = look(cx);
    let (shown, more) = match limit {
        Some((limit, more)) if lines.len() > limit => (&lines[..limit], Some((lines.len() - limit, more))),
        _ => (lines, None),
    };
    let surface = look.surface;
    let head = text(div(), 400, 12., 16.)
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(4.))
        .child(div().min_w_0().flex_1().truncate().text_color(look.text_secondary).child(path.unwrap_or_default().to_string()))
        .children(open.map(|open| {
            text(plain_button("open", "Open diff"), 400, 12., 16.)
                .flex_none()
                .rounded(radius::SM)
                .px(px(6.))
                .py(px(2.))
                .font(look.sans.clone())
                .text_color(look.foreground)
                .hover(move |button| button.bg(surface))
                .child("Open diff")
                .on_click(open)
        }));
    let rows = shown.iter().map(|(mark, line)| {
        let (back, color) = match mark {
            '-' => (Some(fade(look.danger, 0.15)), look.danger),
            '+' => (Some(fade(look.success, 0.15)), look.success),
            _ => (None, look.text_secondary),
        };
        div().px(px(8.)).whitespace_nowrap().text_color(color).when_some(back, |row, back| row.bg(back)).child(plain(format!("{mark} {line}")))
    });
    let foreground = look.foreground;
    let more = more.map(|(rest, more)| {
        let label = if rest == 1 { "+1 line".to_string() } else { format!("+{rest} lines") };
        text(plain_button("more", label.clone()), 400, 12., 16.)
            .self_start()
            .px(px(8.))
            .py(px(2.))
            .font(look.sans.clone())
            .text_color(look.text_secondary)
            .hover(move |button| button.text_color(foreground))
            .child(label)
            .on_click(more)
    });
    // The lines are as wide as the widest, so that a colour goes on past the edge as the view moves over.
    let body = Sideways::new(div().id("lines").flex().overflow_x_scroll().child(div().flex().flex_col().min_w_full().flex_none().children(rows)));
    text(div(), 400, 12., 16.)
        .id(id)
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .rounded(radius::MD)
        .bg(look.surface_muted)
        .font_family(mono_family(cx))
        .child(head)
        .child(body)
        .children(more)
        .into_any_element()
}

/// What Agent's own approval before a push names: the branch, the hook files and the hooks Git's configuration defines.
#[derive(Clone, Debug, PartialEq)]
pub struct PushHooks {
    pub branch: String,
    pub files: Vec<String>,
    pub commands: Vec<(String, String)>,
}

/// The hooks a permission request asks to run; None for any other request.
pub fn push_hooks(tool: &Value) -> Option<PushHooks> {
    let asked = &tool["_meta"]["ade"]["pushHooks"];
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    Some(PushHooks {
        branch: asked["branch"].as_str()?.into(),
        files: list(&asked["files"]).iter().map(text).collect(),
        commands: list(&asked["commands"]).iter().map(|hook| (text(&hook["name"]), text(&hook["command"]))).collect(),
    })
}

/// The branch and the hooks a push would run, which the person approves by name.
fn push_hooks_view(hooks: &PushHooks, cx: &App) -> AnyElement {
    let look = look(cx);
    let mono = mono_family(cx);
    let value = |words: &str| div().min_w_0().font_family(mono.clone()).child(plain(words.to_string()));
    let mut rows = vec![("Branch", value(&hooks.branch))];
    rows.extend(hooks.files.iter().map(|file| ("Hook file", value(file))));
    rows.extend(hooks.commands.iter().map(|(name, command)| ("Configured hook", div().min_w_0().flex().flex_wrap().gap(px(8.)).child(plain(name.clone())).child(value(command).flex_1()))));
    // The names take the width of the widest, which is the same three words each time.
    let wide = if hooks.commands.is_empty() { if hooks.files.is_empty() { 40. } else { 51. } } else { 96. };
    let rows = rows
        .into_iter()
        .map(|(name, value)| div().flex().gap(px(12.)).child(div().flex_none().w(px(wide)).data("tag", "dt").text_color(look.text_secondary).child(name)).child(value.flex_1().data("tag", "dd")));
    text(div(), 400, 12., 16.).data("approval-detail", "push-hooks").flex().flex_col().min_w_0().gap(px(2.)).children(rows).into_any_element()
}

/// What a permission request is about: the command it runs or the changes it makes (`ToolPreview`).
pub fn tool_preview(tool: &Value, cx: &App) -> Vec<AnyElement> {
    let mut parts = Vec::new();
    if let Some(hooks) = push_hooks(tool) {
        parts.push(push_hooks_view(&hooks, cx));
    }
    if let Some(command) = tool["rawInput"]["command"].as_str() {
        parts.push(code(format!("$ {command}"), cx).into_any_element());
    }
    for (ix, change) in changes(tool["content"].as_array().map_or(&[], Vec::as_slice)).enumerate() {
        let lines = diff_lines(change.old.as_deref().unwrap_or_default(), change.new.as_deref().unwrap_or_default());
        parts.push(diff_preview(("change", ix), change.path.as_deref(), &lines, None, None, cx));
    }
    parts
}

impl Transcript {
    /// The calls of a row but those of the user's own shell, whose output is an answer.
    pub(super) fn draw_tools(&mut self, row: &Rc<Row>, calls: &[Rc<Call>], window: &mut Window, cx: &mut Context<Transcript>) -> Option<AnyElement> {
        let calls: Vec<Rc<Call>> = calls.iter().filter(|call| !is_shell_result(call)).cloned().collect();
        let last = calls.last()?;
        let look = look(cx);
        let (secondary, danger, foreground) = (look.text_secondary, look.danger, look.foreground);
        let (open, id) = (self.is_open(row, None, cx), row.id);
        let running = calls.iter().any(|call| call.is_running());
        let color = if calls.iter().any(|call| call.failed()) { danger } else { secondary };
        let now = super::times::now();
        let head = disclosure("calls", open, Some(kind_icon(&last.kind)), summary(&calls), running, color, cx.listener(move |this, _, _, cx| this.toggle(id, None, cx)));
        let head = if calls.iter().any(|call| call.failed()) { head.data("class", "text-danger") } else { head };
        let mut column = div().flex().flex_col().gap(px(4.)).child(head);
        let inline = self.inline_diffs(cx);
        for (ix, call) in calls.iter().enumerate() {
            if !open {
                column = column.children(call.is_running().then(|| progress_line(call, now, cx)));
                continue;
            }
            let shown = self.is_open(row, Some(ix), cx);
            let color = if call.failed() {
                danger
            } else if call.completed() {
                foreground
            } else {
                secondary
            };
            let line =
                disclosure("call", shown, Some(kind_icon(&call.kind)), call.title.clone(), call.is_running(), color, cx.listener(move |this, _, _, cx| this.toggle(id, Some(ix), cx))).pl(px(20.));
            let line = if call.failed() { line.data("class", "text-danger") } else { line };
            let mut part = div()
                .id(("call", ix))
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(4.))
                .when(call.script.is_some(), |part| part.ml(px(32.)).border_l_1().border_color(self::look(cx).border).pl(px(4.)))
                .child(line);
            if let Some(script) = &call.script {
                part = part.data("script", script);
            }
            part = part.children(call.is_running().then(|| progress_line(call, now, cx)));
            part = if shown { part.child(self.draw_call(id, ix, call, window, cx)) } else { part.children(self.draw_inline(row, ix, call, inline, cx)) };
            column = column.child(part);
        }
        if !open {
            for (ix, call) in calls.iter().enumerate() {
                column = column.children(self.draw_inline(row, ix, call, inline, cx));
            }
        }
        Some(column.into_any_element())
    }

    fn open_diff(&self, change: &Change, cx: &mut Context<Transcript>) -> Option<Click> {
        let path = change.path.clone().filter(|path| self.can.diff && !path.is_empty())?;
        let request = DiffRequest { owner: self.session.to_string(), path, old: change.old.clone(), new: change.new.clone() };
        Some(Box::new(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(Act::Diff(request.clone())))))
    }

    /// What a finished edit changed, under its closed call, as the terminal shows it with `inline_diffs`.
    fn draw_inline(&mut self, row: &Rc<Row>, ix: usize, call: &Rc<Call>, on: bool, cx: &mut Context<Transcript>) -> Option<AnyElement> {
        if !on || !call.completed() {
            return None;
        }
        let id = row.id;
        let mut shown: Vec<(Change, Rc<Vec<DiffLine>>)> = Vec::new();
        for (nth, change) in changes(&call.content).enumerate() {
            let lines = self.diff(id, ix, nth, call, || diff_lines(change.old.as_deref().unwrap_or_default(), change.new.as_deref().unwrap_or_default()));
            if !lines.is_empty() {
                shown.push((change, lines));
            }
        }
        if shown.is_empty() {
            let (change, lines) = edit_output(call)?;
            shown.push((change, Rc::new(lines)));
        }
        let previews: Vec<_> = shown
            .iter()
            .enumerate()
            .map(|(nth, (change, lines))| {
                let row = row.clone();
                let more: Click = Box::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    for part in [None, Some(ix)] {
                        if !this.is_open(&row, part, cx) {
                            this.toggle(id, part, cx);
                        }
                    }
                }));
                diff_preview(("inline", nth), change.path.as_deref(), lines, self.open_diff(change, cx), Some((INLINE_DIFF_LINES, more)), cx)
            })
            .collect();
        Some(div().id(("inline-of", ix)).data("inline-diff", &call.id).flex().flex_col().gap(px(4.)).pl(px(20.)).children(previews).into_any_element())
    }

    /// A call's command or input, its changes, the last lines of its output and its exit code. A record the host cut to
    /// fit says so.
    pub(super) fn draw_call(&mut self, row: i64, ix: usize, call: &Rc<Call>, _: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        let mut parts: Vec<AnyElement> = input_of(call).filter(|input| !input.is_empty()).map(|input| code(input, cx).into_any_element()).into_iter().collect();
        for (nth, change) in changes(&call.content).enumerate() {
            let lines = self.diff(row, ix, nth, call, || diff_lines(change.old.as_deref().unwrap_or_default(), change.new.as_deref().unwrap_or_default()));
            parts.push(diff_preview(("change", nth), change.path.as_deref(), &lines, self.open_diff(&change, cx), None, cx));
        }
        parts.extend(output_tail(call).map(|tail| code(tail, cx).into_any_element()));
        let look = look(cx);
        parts.extend(exit_code(call).map(|exit| text(div(), 400, 12., 16.).text_color(look.text_secondary).child(plain(format!("exit code {exit}"))).into_any_element()));
        let content = Value::Array(call.content.clone());
        if let Some(cut) = truncation(&call.input).or_else(|| truncation(&content)).or_else(|| truncation(&call.output)) {
            let words = format!("Truncated: {cut} of this record was cut to keep the session small");
            parts.push(
                text(div(), 400, 12., 16.).flex().items_center().gap(px(4.)).text_color(look.warning).child(icon("circle-alert", 14.)).child(div().min_w_0().child(plain(words))).into_any_element(),
            );
        }
        div().flex().flex_col().min_w_0().gap(px(4.)).pl(px(32.)).children(parts).into_any_element()
    }

    /// A command the user ran in the shell: its state and its output, open as an answer is.
    pub(super) fn draw_shell(&mut self, row: i64, ix: usize, call: &Rc<Call>, window: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        let look = look(cx);
        let words = if call.is_running() {
            "Running command…"
        } else if call.completed() {
            "Command completed"
        } else {
            "Command failed"
        };
        let state = text(div(), 400, 12., 16.).text_color(if call.failed() { look.danger } else { look.text_secondary }).child(plain(words).pretty());
        div().id(("shell", ix)).data("shell-result", &call.status).child(state).child(self.draw_call(row, 1000 + ix, call, window, cx)).into_any_element()
    }
}

fn progress_line(call: &Call, now: u64, cx: &App) -> AnyElement {
    text(div(), 400, 12., 16.)
        .data("tool-progress", &call.id)
        .truncate()
        .pl(px(20.))
        .text_color(look(cx).text_secondary)
        .font_features(crate::ui::kit::tabular())
        .child(progress(call, now))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn call(kind: &str, input: Value, content: Value) -> Call {
        Call { kind: kind.into(), status: "completed".into(), title: "Run".into(), input, content: content.as_array().cloned().unwrap_or_default(), ..Default::default() }
    }

    fn said(text: &str) -> Value {
        json!([{ "type": "content", "content": { "type": "text", "text": text } }])
    }

    #[test]
    fn a_call_shows_its_command_its_cell_or_its_input() {
        assert_eq!(input_of(&call("execute", json!({ "command": "ls" }), Value::Null)).as_deref(), Some("$ ls"));
        assert_eq!(input_of(&call("edit", json!({ "new_source": "x = 1" }), Value::Null)).as_deref(), Some("x = 1"));
        assert_eq!(input_of(&call("edit", json!({ "file_path": "a" }), Value::Null)), None);
        assert_eq!(input_of(&call("read", json!({ "path": "a" }), Value::Null)).as_deref(), Some("{\n  \"path\": \"a\"\n}"));
        assert_eq!(input_of(&call("read", Value::Null, Value::Null)), None);
    }

    #[test]
    fn an_output_shows_its_last_lines() {
        let long: String = (0..50).map(|line| format!("{line}\n")).collect();
        let tail = output_tail(&call("execute", Value::Null, said(&long))).unwrap();
        assert!(tail.starts_with("…\n10\n") && tail.ends_with("\n49"));
        assert_eq!(output_tail(&call("execute", Value::Null, said("one\n"))).as_deref(), Some("one"));
        let running = Call { status: "in_progress".into(), ..call("execute", Value::Null, said("one")) };
        assert_eq!(output_tail(&running), None);
    }

    #[test]
    fn a_running_call_says_its_time_and_its_newest_line() {
        let running = Call { started: Some(1_000), ..call("execute", Value::Null, said("one\ntwo\n")) };
        assert_eq!(progress(&running, 4_500), "3s · two");
        assert_eq!(progress(&Call { content: Vec::new(), ..running.clone() }, 4_500), "3s");
        assert_eq!(progress(&Call { started: None, ..running }, 4_500), "two");
    }

    #[test]
    fn a_line_of_calls_counts_them_and_the_failed() {
        let one = Rc::new(call("read", Value::Null, Value::Null));
        let failed = Rc::new(Call { status: "failed".into(), title: "Edit".into(), ..(*one).clone() });
        assert_eq!(summary(std::slice::from_ref(&one)), "1 tool call: Run");
        assert_eq!(summary(&[one, failed]), "2 tool calls, 1 failed: Edit");
    }

    #[test]
    fn a_push_names_its_hooks() {
        let tool = json!({ "_meta": { "ade": { "pushHooks": { "branch": "main", "files": [".githooks/pre-push"], "commands": [{ "name": "check", "command": "make" }] } } } });
        assert_eq!(push_hooks(&tool), Some(PushHooks { branch: "main".into(), files: vec![".githooks/pre-push".into()], commands: vec![("check".into(), "make".into())] }));
        assert_eq!(push_hooks(&json!({ "_meta": { "ade": { "pushHooks": { "branch": 1 } } } })), None);
        assert_eq!(push_hooks(&Value::Null), None);
    }
}
