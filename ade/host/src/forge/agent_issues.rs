//! The issue tools of a session's agent, by T3 Code's names, on the tracker of its folder's repository. The links of a
//! thread are in `issue_links.rs`; the agent's own permission mode decides whether a call runs.

use crate::shell::AppHandle;
use ade_core::store::SessionMeta;
use serde::Deserialize;
use serde_json::{Value, json};

use super::agent::{self, BAD_CURSOR, BODY, Desk, PAGE, cursor, cut, or_null, page_of, parse, text};
use super::issue_links::{Target, Tracker, number};
use super::pr::ForgeQuery;
use super::{ForgeAction, ForgeIssueInput, ForgeKind, Provider};

const ISSUES: ForgeKind = ForgeKind::Issues;
const MAX_TITLE: usize = 1024;
const MAX_BODY: usize = 65_536;

/// The tools with their input and what each may do, as `tools/list` gives them.
pub(crate) fn tools() -> Vec<Value> {
    let words = json!({"type": "string", "minLength": 1});
    let target = |more: Value| {
        let mut all = json!({
            "url": {"type": "string", "minLength": 1, "description": "The issue's web URL. Preferred when you have it."},
            "key": {"type": "string", "minLength": 1, "description": "The issue's number in this thread's repository or project."},
            "projectId": {"type": "string", "description": "This thread's project."},
        });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    let texts = |most: u32| json!({"type": "array", "items": words, "maxItems": most});
    let body = json!({"type": "string", "minLength": 1, "maxLength": MAX_BODY});
    let tool = |name: &str, title: &str, description: &str, properties: Value, required: &[&str], (reads, again): (bool, bool)| {
        let mut schema = json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false});
        if schema["properties"]["key"].is_object() {
            schema["anyOf"] = json!([{"required": ["url"]}, {"required": ["key"]}]);
        }
        json!({
            "name": name, "description": description, "inputSchema": schema,
            "annotations": {"title": title, "readOnlyHint": reads, "destructiveHint": false, "idempotentHint": again, "openWorldHint": true},
        })
    };
    vec![
        tool(
            "list_issues",
            "List issues",
            "List issues in this thread's tracker, newest updated first. Pass the returned nextCursors as cursors for the next page.",
            json!({
                "projectId": {"type": "string", "description": "This thread's project."}, "state": {"enum": ["open", "closed", "all"], "description": "Defaults to open."},
                "query": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Free text the tracker matches itself."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}, "cursors": {"type": "object", "additionalProperties": {"type": "string"}},
            }),
            &[],
            (true, true),
        ),
        tool("read_issue", "Read issue", "Read an issue: body, state, labels, assignees and recent comments. Pass its url, or its key.", target(json!({})), &[], (true, true)),
        tool(
            "create_issue",
            "Create issue",
            "File an issue in this thread's tracker. Labels must exist there.",
            json!({
                "projectId": {"type": "string", "description": "This thread's project."}, "title": {"type": "string", "minLength": 1, "maxLength": MAX_TITLE},
                "body": {"type": "string", "maxLength": MAX_BODY}, "labels": texts(50), "assignees": texts(25),
            }),
            &["title"],
            (false, false),
        ),
        tool("comment_on_issue", "Comment on issue", "Post a comment on an issue.", target(json!({"body": body})), &["body"], (false, false)),
        tool(
            "set_issue_state",
            "Set issue state",
            "Move an issue to one of its states. read_issue lists them under states.",
            target(json!({"state": {"type": "string", "minLength": 1, "description": "A state name from read_issue's states."}})),
            &["state"],
            (false, true),
        ),
    ]
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct List {
    project_id: Option<String>,
    state: String,
    query: String,
    limit: Option<u32>,
    cursors: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Create {
    project_id: Option<String>,
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    assignees: Vec<String>,
}

pub(crate) fn call(app: &AppHandle, meta: &SessionMeta, tool: &str, input: Value) -> Result<Value, String> {
    agent::desk(app, meta)?.issues(meta, tool, input)
}

/// `field` taken off, so what is left names the issue alone.
fn taken(input: &mut Value, field: &str) -> Result<String, String> {
    match input.as_object_mut().and_then(|fields| fields.remove(field)) {
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value),
        _ => Err(format!("Pass {field}.")),
    }
}

/// The states an issue may be moved to. Azure Boards names those of each type; elsewhere an issue is open or closed.
fn states(provider: Provider, item: &Value) -> Value {
    let named = |rows: &[(&str, &str)]| rows.iter().map(|(category, name)| json!({"category": category, "name": name})).collect();
    match provider {
        Provider::AzureDevops => item["states"].clone(),
        Provider::Github => named(&[("open", "Open"), ("closed", "Completed"), ("closed", "Not planned")]),
        _ => named(&[("open", "Open"), ("closed", "Closed")]),
    }
}

fn state(provider: Provider, item: &Value) -> Value {
    let closed = item["state"] == "CLOSED";
    let name = match (item["stateName"].as_str(), provider, text(&item["stateReason"])) {
        (Some(name), ..) => name,
        _ if !closed => "Open",
        (_, Provider::Github, "NOT_PLANNED") => "Not planned",
        (_, Provider::Github, "DUPLICATE") => "Duplicate",
        (_, Provider::Github, "COMPLETED") => "Completed",
        _ => "Closed",
    };
    json!({"category": if closed { "closed" } else { "open" }, "name": name})
}

fn names(list: &Value, field: &str) -> Vec<Value> {
    list.as_array().into_iter().flatten().map(|each| each[field].clone()).filter(|name| name.as_str().is_some_and(|name| !name.is_empty())).collect()
}

impl Desk {
    pub(super) fn issues(&self, meta: &SessionMeta, tool: &str, mut input: Value) -> Result<Value, String> {
        let tracker = Tracker::of(&self.reach)?;
        if tool == "list_issues" {
            return self.list_issues(meta, &tracker, parse(input)?);
        }
        if tool == "create_issue" {
            return self.create_issue(meta, &tracker, parse(input)?);
        }
        // Taken off first: what is left names the issue alone.
        let field = match tool {
            "comment_on_issue" => "body",
            "set_issue_state" => "state",
            "read_issue" => "",
            _ => return Err("Unknown issue tool.".into()),
        };
        let given = if field.is_empty() { String::new() } else { taken(&mut input, field)? };
        let target: Target = parse(input)?;
        target.own(meta)?;
        let n = number(&target, &tracker.prefix)?;
        match tool {
            "read_issue" => return self.read_issue(n, tracker.identity(meta, n)),
            "comment_on_issue" => {
                if given.len() > MAX_BODY {
                    return Err(format!("A comment holds at most {MAX_BODY} characters."));
                }
                self.act_on(ISSUES, n, || ForgeAction::Comment { body: given.clone() })?;
            }
            _ => self.set_state(n, given.trim())?,
        }
        Ok(tracker.identity(meta, n))
    }

    fn set_state(&self, n: u64, name: &str) -> Result<(), String> {
        let provider = self.reach.provider;
        if provider == Provider::AzureDevops {
            return self.act_on(ISSUES, n, || ForgeAction::SetState { name: name.into() }).map(drop);
        }
        let known = states(provider, &Value::Null);
        let wanted = known.as_array().into_iter().flatten().find(|state| text(&state["name"]).eq_ignore_ascii_case(name)).ok_or_else(|| {
            let names: Vec<&str> = known.as_array().into_iter().flatten().map(|state| text(&state["name"])).collect();
            format!("An issue on {} has no state {name}. Its states: {}.", provider.label(), names.join(", "))
        })?;
        // Setting the state it has already is no change, and some hosts refuse to close a closed issue.
        let now = self.reach.read(&self.place.dir, ISSUES, n)?.0;
        if state(provider, &now) == *wanted {
            return Ok(());
        }
        let (closed, closing) = (now["state"] == "CLOSED", wanted["category"] == "closed");
        // An issue that is closed for another reason opens first: a closed one is not closed again.
        if closed {
            self.act_on(ISSUES, n, || ForgeAction::Reopen)?;
        }
        if closing {
            let reason = match text(&wanted["name"]) {
                "Completed" => "completed",
                "Not planned" => "not planned",
                _ => "",
            };
            self.act_on(ISSUES, n, || ForgeAction::Close { reason: reason.into() })?;
        }
        Ok(())
    }

    fn read_issue(&self, n: u64, mut result: Value) -> Result<Value, String> {
        let provider = self.reach.provider;
        let (item, _) = self.reach.read(&self.place.dir, ISSUES, n)?;
        let can = provider.can_on(ISSUES);
        let mut size = 0;
        // The newest comments that fit one answer, oldest of them first.
        let all: Vec<&Value> = item["comments"].as_array().into_iter().flatten().collect();
        let mut comments: Vec<Value> = all
            .iter()
            .rev()
            .map(|said| json!({"id": said["id"], "author": or_null(text(&said["author"]["login"])), "body": cut(text(&said["body"]), BODY), "createdAt": said["createdAt"]}))
            .take_while(|said| {
                size += said.to_string().len();
                size <= PAGE
            })
            .collect();
        comments.reverse();
        let truncated = comments.len() < all.len() || all.len() >= 100 || item["commentsError"].is_string();
        let does = |what: &str| can.contains(&what);
        result.as_object_mut().unwrap().extend(
            json!({
                "displayKey": format!("#{n}"), "title": item["title"], "state": state(provider, &item), "writable": does("issue_write"),
                "capabilities": {"edit": does("edit"), "comment": does("comment"), "labels": does("labels"), "assignees": does("assignees"), "reactions": does("reactions")},
                "states": states(provider, &item), "author": or_null(text(&item["author"]["login"])), "assignees": names(&item["assignees"], "login"), "labels": names(&item["labels"], "name"),
                "createdAt": item["createdAt"], "updatedAt": item["updatedAt"], "closedAt": or_null(text(&item["closedAt"])),
                "body": cut(text(&item["body"]), PAGE), "comments": comments, "commentsTruncated": truncated,
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        Ok(result)
    }

    fn list_issues(&self, meta: &SessionMeta, tracker: &Tracker, input: List) -> Result<Value, String> {
        Target { project_id: input.project_id, ..Target::default() }.own(meta)?;
        let provider = self.reach.provider;
        let scope = text(&tracker.identity(meta, 1)["scope"]).to_string();
        if input.cursors.keys().any(|key| *key != scope) {
            return Err(BAD_CURSOR.into());
        }
        let offset = match input.cursors.get(&scope).map(|given| page_of(given)).transpose()? {
            None => 0,
            Some(("issues", offset, _)) if offset <= 400 => offset,
            Some(_) => return Err(BAD_CURSOR.into()),
        };
        let limit = input.limit.unwrap_or(30).clamp(1, 100) as usize;
        let mut query = ForgeQuery { state: input.state, search: input.query, limit: (offset + limit + 1) as u32, ..ForgeQuery::default() };
        if provider == Provider::Github {
            query.search = format!("{} sort:updated-desc", query.search).trim().to_string();
        }
        let mut listed = self.reach.list(&self.place.dir, ISSUES, &query)?;
        if provider != Provider::Github {
            listed.sort_by(|a, b| text(&b["updatedAt"]).cmp(text(&a["updatedAt"])));
        }
        let more = listed.len() > offset + limit;
        let issues: Vec<Value> = listed
            .iter()
            .skip(offset)
            .take(limit)
            .map(|item| {
                let n = item["number"].as_u64().unwrap_or_default();
                let mut row = tracker.identity(meta, n);
                row.as_object_mut().unwrap().extend(
                    json!({
                        "displayKey": format!("#{n}"), "title": item["title"], "state": state(provider, item), "author": or_null(text(&item["author"]["login"])),
                        "assignees": names(&item["assignees"], "login"), "labels": names(&item["labels"], "name"), "updatedAt": item["updatedAt"],
                    })
                    .as_object()
                    .unwrap()
                    .clone(),
                );
                row
            })
            .collect();
        let next = if more { json!({scope: cursor("issues", offset + limit, "")}) } else { json!({}) };
        Ok(json!({"issues": issues, "nextCursors": next, "errors": []}))
    }

    fn create_issue(&self, meta: &SessionMeta, tracker: &Tracker, input: Create) -> Result<Value, String> {
        Target { project_id: input.project_id, ..Target::default() }.own(meta)?;
        if input.title.trim().is_empty() || input.title.chars().count() > MAX_TITLE {
            return Err(format!("An issue needs a title of at most {MAX_TITLE} characters. Nothing was filed."));
        }
        if input.body.len() > MAX_BODY {
            return Err(format!("An issue's body holds at most {MAX_BODY} characters. Nothing was filed."));
        }
        if input.labels.len() > 50 || input.assignees.len() > 25 {
            return Err("At most 50 labels and 25 assignees go with one issue. Nothing was filed.".into());
        }
        let made = self.reach.create_issue(&self.place.dir, &ForgeIssueInput { title: input.title, body: input.body, labels: input.labels, assignees: input.assignees })?;
        let n = made.url.rsplit('/').next().and_then(|tail| tail.parse::<u64>().ok()).ok_or("The tracker accepted the issue but did not name it. Find it with list_issues.")?;
        let mut result = tracker.identity(meta, n);
        result["displayKey"] = json!(format!("#{n}"));
        // Filed, but a part of it was refused.
        if made.message.contains("not saved") {
            result["note"] = json!(made.message);
        }
        Ok(result)
    }
}
