//! Copilot's tool calls as ACP tool calls.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::codex::{content_text, hunk_texts};
use super::text;
use crate::event::{Event, SUBAGENT};

/// A picture Copilot made that is larger than this stays a file.
const MAX_IMAGE: u64 = 20 << 20;

/// A call that has started, which its end is read against.
#[derive(Clone)]
pub(super) struct Call {
    kind: &'static str,
    name: String,
    args: Value,
}

/// A started call and the row that shows it; None for one the thread shows another way: a question, a plan, the to-do list.
pub(super) fn start(data: &Value, parent: &str) -> Option<(Call, Event)> {
    let (name, args) = (text(&data["toolName"]), &data["arguments"]);
    let server = data["mcpServerName"].as_str();
    if server.is_none() && hidden(&name, args) {
        return None;
    }
    let arg = |key: &str| args[key].as_str().map(str::trim).filter(|value| !value.is_empty());
    let path = path_of(args);
    let read = name == "view";
    let (kind, title) = match name.as_str() {
        _ if server.is_some() => ("other", format!("{}.{}", server.unwrap_or_default(), data["mcpToolName"].as_str().unwrap_or(&name))),
        "bash" | "powershell" | "shell" | "local_shell" => ("execute", arg("command").unwrap_or(&name).to_string()),
        "create" | "edit" | "write" | "str_replace" | "apply_patch" => ("edit", format!("Edit {}", path.as_deref().unwrap_or("files"))),
        "glob" | "grep" | "rg" => ("search", format!("Search {}", arg("pattern").unwrap_or_default())),
        "web_fetch" => ("fetch", arg("url").unwrap_or(&name).to_string()),
        "web_search" => ("fetch", format!("Search {}", arg("query").unwrap_or_default())),
        "view" => ("read", format!("Read {}", path.as_deref().unwrap_or_default())),
        "task" => (SUBAGENT, arg("description").or(arg("agent_type")).unwrap_or("Subagent").to_string()),
        _ => ("other", data["toolTitle"].as_str().unwrap_or(&name).to_string()),
    };
    let event = Event::ToolCall {
        id: text(&data["toolCallId"]),
        title,
        kind: kind.into(),
        status: "in_progress".into(),
        input: if kind == "edit" { Value::Null } else { args.clone() },
        content: if kind == "edit" { proposed(args, path.as_deref()) } else { Vec::new() },
        locations: path.filter(|_| read).map(|path| json!({"path": path})).into_iter().collect(),
        parent: parent.into(),
    };
    Some((Call { kind, name, args: args.clone() }, event))
}

/// What a finished call changes in its row, after the pictures and the writes it made. `shown` is the end of a command's
/// output, which the answer leaves out when Copilot saved a long one to a file.
pub(super) fn complete(call: &Call, data: &Value, shown: Option<&str>, cwd: &Path) -> Vec<Event> {
    let result = &data["result"];
    let exit = data["shellExecution"]["exitCode"].as_i64();
    let failed = data["success"] != true || exit.unwrap_or_default() != 0;
    let answer = result["content"].as_str().or(data["error"]["message"].as_str()).unwrap_or_default();
    let mut events: Vec<Event> = result["structuredContent"]["imageGeneration"]["images"].as_array().into_iter().flatten().filter_map(|image| picture(image["savedPath"].as_str()?)).collect();
    let (content, output) = match call.kind {
        "execute" => {
            let truncated = result["contents"].as_array().into_iter().flatten().find(|block| block["type"] == "shell_exit" && block["outputTruncated"] == true);
            let output = match truncated {
                Some(block) => shown.filter(|tail| !tail.is_empty()).or(block["outputPreview"].as_str()).unwrap_or_default(),
                None if answer.trim().is_empty() => shown.unwrap_or_default(),
                None => without_marker(answer),
            };
            let saved = truncated.and_then(|block| block["outputFilePath"].as_str()).map(|path| format!("\n\nFull output: {path}")).unwrap_or_default();
            (vec![content_text(&format!("{output}{saved}"))], exit.map(|code| json!({"exitCode": code})))
        }
        "edit" if !failed => {
            let changes = changes(result["detailedContent"].as_str().unwrap_or_default(), &data["fileEdits"], path_of(&call.args).as_deref(), cwd);
            events.extend(changes.iter().filter(|change| !change.deleted).flat_map(|change| {
                // The review's root is canonical (`/private/var` on macOS), so the path must be too.
                let path = crate::workspace::canonicalize(&change.path).unwrap_or_else(|_| change.path.clone());
                crate::review::patched(&path, &change.diff)
            }));
            let content = changes.iter().map(Change::content).collect::<Vec<_>>();
            (if content.is_empty() { proposed(&call.args, path_of(&call.args).as_deref()) } else { content }, None)
        }
        "other" if result["contents"].is_array() => (result["contents"].as_array().into_iter().flatten().map(|block| json!({"type": "content", "content": block})).collect(), None),
        _ if answer.is_empty() => (Vec::new(), None),
        _ => (vec![content_text(answer)], None),
    };
    events.push(Event::ToolUpdate {
        id: text(&data["toolCallId"]),
        status: Some(if failed { "failed" } else { "completed" }.into()),
        title: None,
        content: (!content.is_empty()).then_some(content),
        output,
        input: None,
    });
    events
}

impl Call {
    /// A subagent that goes on after its call has ended.
    pub fn in_background(&self) -> bool {
        self.name == "task" && self.args["mode"] == "background"
    }
}

fn hidden(name: &str, args: &Value) -> bool {
    let todos = || {
        let query = args["query"].as_str().unwrap_or_default().to_lowercase();
        query.split(|char: char| !char.is_ascii_alphanumeric() && char != '_').any(|word| matches!(word, "todo" | "todos" | "todo_deps"))
    };
    matches!(name, "ask_user" | "exit_plan_mode" | "report_intent" | "task_complete") || (name == "sql" && todos()) || path_of(args).is_some_and(|path| plan_file(&path))
}

/// `.../session-state/<session>/plan.md`, where Copilot drafts the plan it then proposes.
fn plan_file(path: &str) -> bool {
    let mut parts = path.rsplit(['/', '\\']);
    parts.next() == Some("plan.md") && parts.next().is_some_and(|session| !session.is_empty()) && parts.next() == Some("session-state")
}

fn path_of(args: &Value) -> Option<String> {
    let patched = |patch: &Value| {
        let header = |line: &str| ["*** Add File: ", "*** Update File: ", "*** Delete File: "].into_iter().find_map(|start| line.strip_prefix(start).map(|path| path.trim().to_string()));
        patch.as_str()?.lines().find_map(header)
    };
    let named = args["path"].as_str().map(str::trim).filter(|path| !path.is_empty()).map(str::to_string);
    named.or_else(|| [args, &args["patch"], &args["input"]].into_iter().find_map(patched))
}

/// The change an edit's arguments spell out, before Copilot answers with the real one.
fn proposed(args: &Value, path: Option<&str>) -> Vec<Value> {
    let Some(path) = path else { return Vec::new() };
    let (old, new) = (args["old_str"].as_str().unwrap_or_default(), args["new_str"].as_str().or(args["file_text"].as_str()).unwrap_or_default());
    if old.is_empty() && new.is_empty() {
        return Vec::new();
    }
    vec![json!({"type": "diff", "path": path, "oldText": old, "newText": new})]
}

struct Change {
    path: PathBuf,
    diff: String,
    deleted: bool,
}

impl Change {
    fn content(&self) -> Value {
        let (old, new) = hunk_texts(&self.diff);
        json!({"type": "diff", "path": self.path, "oldText": old, "newText": new})
    }
}

/// The files of a `git diff`, named as Copilot's `edits` do when they match one to one.
fn changes(diff: &str, edits: &Value, path: Option<&str>, cwd: &Path) -> Vec<Change> {
    let files: Vec<&str> = diff.trim_start().split("diff --git ").skip(1).collect();
    let edits: Vec<&Value> = edits.as_array().into_iter().flatten().collect();
    let alone = files.len() == 1;
    let change = |(ix, file): (usize, &&str)| {
        let header = |start: &str| file.lines().take_while(|line| !line.starts_with("@@")).find_map(|line| line.strip_prefix(start));
        let edit = edits.get(ix).filter(|_| edits.len() == files.len());
        let named = edit.and_then(|edit| edit["path"].as_str()).or(path.filter(|_| alone)).or(header("+++ b/")).or(header("--- a/"))?;
        Some(Change { path: cwd.join(named), diff: file.to_string(), deleted: header("+++ ") == Some("/dev/null") || edit.is_some_and(|edit| edit["kind"] == "delete") })
    };
    files.iter().enumerate().filter_map(change).collect()
}

/// A command's output without the line Copilot adds for its model.
fn without_marker(output: &str) -> &str {
    let text = output.trim_end();
    let Some((before, marker)) = text.rsplit_once('<') else { return output };
    let marked = marker
        .strip_suffix('>')
        .is_some_and(|marker| (marker.starts_with("shellId: ") && marker.contains(" completed with exit code ")) || marker.starts_with("command with") || marker.starts_with("command started"));
    if marked { before.strip_suffix('\n').unwrap_or(before) } else { output }
}

/// A picture Copilot saved, to show in the thread.
fn picture(path: &str) -> Option<Event> {
    use base64::Engine;
    let path = Path::new(path);
    let mime = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return None,
    };
    if !path.metadata().is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_IMAGE) {
        return None;
    }
    Some(Event::AgentImage { mime: mime.into(), data: base64::engine::general_purpose::STANDARD.encode(std::fs::read(path).ok()?) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(start_data: Value, end: Value) -> (Event, Vec<Event>) {
        let (call, event) = start(&start_data, "").unwrap();
        (event, complete(&call, &end, Some("tail"), Path::new("/repo")))
    }

    fn update(events: &[Event]) -> (&str, String, Option<Value>) {
        let Some(Event::ToolUpdate { status, content, output, .. }) = events.last() else { panic!("{events:?}") };
        let content = content.as_ref().unwrap();
        (status.as_deref().unwrap(), content.iter().map(|block| block["content"]["text"].as_str().unwrap_or_default()).collect(), output.clone())
    }

    #[test]
    fn a_command_ends_with_its_output_and_exit_code() {
        let call = json!({"toolCallId": "1", "toolName": "bash", "arguments": {"command": "ls"}});
        let (started, ended) =
            run(call.clone(), json!({"toolCallId": "1", "success": true, "result": {"content": "a\nb\n<shellId: 3 completed with exit code 1>"}, "shellExecution": {"exitCode": 1}}));
        assert!(matches!(&started, Event::ToolCall { title, kind, status, .. } if title == "ls" && kind == "execute" && status == "in_progress"));
        assert_eq!(update(&ended), ("failed", "a\nb".into(), Some(json!({"exitCode": 1}))));
        let long = json!({"toolCallId": "1", "success": true, "result": {"content": "start", "contents": [{"type": "shell_exit", "outputTruncated": true, "outputPreview": "start", "outputFilePath": "/tmp/out"}]}, "shellExecution": {"exitCode": 0}});
        assert_eq!(update(&run(call, long).1), ("completed", "tail\n\nFull output: /tmp/out".into(), Some(json!({"exitCode": 0}))));
        assert_eq!(without_marker("x <b> y"), "x <b> y");
    }

    #[test]
    fn an_edit_shows_the_proposed_change_and_then_the_one_that_was_made() {
        let call = json!({"toolCallId": "2", "toolName": "edit", "arguments": {"path": "a.rs", "old_str": "one", "new_str": "two"}});
        let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -3,1 +3,1 @@\n-one\n+two\n";
        let (started, ended) = run(call.clone(), json!({"toolCallId": "2", "success": true, "result": {"detailedContent": diff}, "fileEdits": [{"kind": "edit", "path": "/repo/a.rs"}]}));
        assert!(matches!(&started, Event::ToolCall { content, .. } if content[0]["newText"] == "two" && content[0]["path"] == "a.rs"));
        assert!(matches!(&ended[0], Event::Wrote { path, first: 2, removed: 1, added: 1, .. } if path == "/repo/a.rs"), "{ended:?}");
        assert!(matches!(&ended[1], Event::ToolUpdate { content: Some(content), .. } if content[0]["oldText"] == "one\n" && content[0]["newText"] == "two\n"));
        let refused = run(call, json!({"toolCallId": "2", "success": false, "error": {"message": "No match"}})).1;
        assert_eq!(update(&refused), ("failed", "No match".into(), None));
        assert_eq!(refused.len(), 1, "a refused edit wrote nothing");
    }

    #[test]
    fn a_patch_of_two_files_marks_what_it_kept_of_each() {
        let call = json!({"toolCallId": "3", "toolName": "apply_patch", "arguments": "*** Begin Patch\n*** Add File: new.rs\n+x\n*** End Patch"});
        let diff = "diff --git a/new.rs b/new.rs\n--- /dev/null\n+++ b/new.rs\n@@ -0,0 +1,1 @@\n+x\ndiff --git a/old.rs b/old.rs\n--- a/old.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-y\n";
        let (started, ended) = run(call, json!({"toolCallId": "3", "success": true, "result": {"detailedContent": diff}}));
        assert!(matches!(&started, Event::ToolCall { title, .. } if title == "Edit new.rs"));
        let wrote: Vec<_> = ended.iter().filter_map(|event| if let Event::Wrote { path, added, .. } = event { Some((Path::new(path), *added)) } else { None }).collect();
        assert_eq!(wrote, [(Path::new("/repo/new.rs"), 1)], "a deleted file has no lines to mark");
        assert!(matches!(ended.last(), Some(Event::ToolUpdate { content: Some(content), .. }) if content.len() == 2 && Path::new(content[1]["path"].as_str().unwrap()) == Path::new("/repo/old.rs")));
    }

    #[test]
    fn what_the_thread_shows_another_way_has_no_row() {
        let call = |name: &str, args: Value| start(&json!({"toolCallId": "4", "toolName": name, "arguments": args}), "").is_some();
        assert!(!call("ask_user", json!({})));
        assert!(!call("sql", json!({"query": "UPDATE todos SET status = 'done'"})));
        assert!(!call("create", json!({"path": "/home/x/.copilot/session-state/abc/plan.md", "file_text": "# Plan"})));
        assert!(call("sql", json!({"query": "SELECT * FROM methodology"})));
        assert!(call("create", json!({"path": "/repo/plan.md", "file_text": "# Plan"})));
        let other = json!({"toolCallId": "5", "toolName": "ask_user", "mcpServerName": "web", "mcpToolName": "ask_user", "arguments": {}});
        assert!(matches!(start(&other, "task-1"), Some((_, Event::ToolCall { title, parent, .. })) if title == "web.ask_user" && parent == "task-1"));
    }
}
