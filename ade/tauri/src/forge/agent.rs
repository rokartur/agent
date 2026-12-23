//! The pull request tools of a session's agent, by T3 Code's names. The bridge (`ipc/pull_requests.rs`) proves the
//! session; these work only in its folder and on the repository of its remote. The agent's own permission mode decides
//! whether a call runs, so nothing here asks twice, except before a push that runs the repository's hooks.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use ade_core::forge::{self, Outcome};
use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

use super::pr::{self, ForgeLineComment, ForgeQuery};
use super::run::{Cli, Program, WRITE};
use super::stack::{self, ForgeStackAction};
use super::{Blocked, ForgeAction, ForgeGitAction, ForgeKind, ForgeScope, Place, Provider, Reach, WatchTarget, forgejo, git, guide, link, place, push_hooks, settings, watch};
use crate::ipc::Sessions;
use crate::ipc::app_approval::{self, Reply};

const PRS: ForgeKind = ForgeKind::PullRequests;
/// What one answer holds of a diff, a conversation or a body, in bytes: enough to work with, little enough to read.
const PAGE: usize = 60_000;
const BODY: usize = 20_000;
const BAD_CURSOR: &str = "This cursor is not from this tool. Pass a nextCursor from its last result.";
const HOOKS_DECLINED: &str = "The person declined to run this repository's push hooks. Nothing was pushed and no PR was opened.";
const HOOKS_UNANSWERED: &str = "Agent has no approval from the person for this repository's push hooks. Nothing was pushed and no PR was opened. Call again to ask.";
const HOOKS_SKIPPED: &str = "The repository's push hooks were not run, because no turn was running for Agent to ask a person to approve them in.";
const HOOKS_CHANGING: &str = "This repository's push hooks kept changing while approval was asked. Nothing was pushed.";
const HOOKS_ASKED_AT_MOST: usize = 3;

/// The tools with their input and what each may do, as `tools/list` gives them.
pub(crate) fn tools() -> Vec<Value> {
    let text = json!({"type": "string", "minLength": 1});
    let texts = |most: u32| json!({"type": "array", "items": {"type": "string", "minLength": 1}, "minItems": 1, "maxItems": most});
    let flag = json!({"type": "boolean"});
    let states = json!({"type": "array", "items": {"enum": ["open", "closed", "merged"]}, "minItems": 1});
    let tool = |name: &str, title: &str, description: &str, properties: Value, required: &[&str], (reads, destroys, again, web): (bool, bool, bool, bool)| {
        json!({
            "name": name, "description": description,
            "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false},
            "annotations": {"title": title, "readOnlyHint": reads, "destructiveHint": destroys, "idempotentHint": again, "openWorldHint": web},
        })
    };
    let target = json!({"url": text, "number": {"type": "integer", "minimum": 1}, "host": text, "repository": text, "threadId": text});
    let on_pr = |more: Value| {
        let mut all = json!({"number": {"type": "integer", "minimum": 1, "description": "Default: branch PR."}, "repository": text});
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    let guide_target = json!({"type": "object", "properties": {"url": text, "number": {"type": "integer", "minimum": 1}, "host": text, "repository": text}, "additionalProperties": false});
    let line = json!({"type": "object", "required": ["path", "line", "body"], "additionalProperties": false, "properties": {
        "path": text, "line": {"type": "integer", "minimum": 1}, "startLine": {"type": "integer", "minimum": 1}, "body": text,
        "side": {"enum": ["new", "old"], "description": "Default new. old: line numbers in the base, for removed lines."}}});
    let (read, link, unlink, edit, write) = ((true, false, true, true), (false, false, true, false), (false, true, true, false), (false, false, true, true), (false, false, false, true));
    vec![
        tool("link_pull_request", "Link pull request to thread", "Link a PR to this thread. Agent shows its status. For several PRs, use `link_pull_requests`.", target.clone(), &[], link),
        tool(
            "link_pull_requests",
            "Link pull requests to thread",
            "Link several PRs to this thread. Use it instead of one `link_pull_request` per PR. URLs that are not PRs of this repository come back in `invalidUrls`.",
            json!({"threadId": text, "urls": {"type": "array", "items": text, "minItems": 1, "maxItems": 100}}),
            &["urls"],
            link,
        ),
        tool("unlink_pull_request", "Unlink pull request from thread", "Remove a PR link from this thread. Succeeds with `wasLinked=false` when it was not linked.", target, &[], unlink),
        tool(
            "unlink_pull_requests",
            "Unlink pull requests by state",
            "Unlink this thread's PRs whose state is in `states`. Use it instead of one `unlink_pull_request` per PR. PRs with no known state stay linked.",
            json!({"threadId": text, "states": states}),
            &["states"],
            unlink,
        ),
        tool(
            "list_thread_pull_requests",
            "List thread pull requests",
            "List this thread's PRs, with state and stack order (bottom to top). Not an end-of-work check.",
            json!({"threadId": text, "states": states}),
            &[],
            (true, false, true, false),
        ),
        tool(
            "write_pull_request_guides",
            "Write pull request guides",
            "Start PR guides for up to 20 PRs. Joins runs for the same head. Runs take minutes. Use `read_pull_request_guide`.",
            json!({"pullRequests": {"type": "array", "items": guide_target, "minItems": 1, "maxItems": 20}}),
            &["pullRequests"],
            write,
        ),
        tool(
            "read_pull_request_guide",
            "Read pull request guide",
            "Read the PR guide written since Agent started (null if absent) and its run state. Never starts a run.",
            guide_target["properties"].clone(),
            &[],
            read,
        ),
        tool(
            "pull_request_read",
            "Read pull request",
            "PR state and check counts.",
            on_pr(json!({
                "include": {"type": "array", "items": {"enum": ["body", "checks", "threads", "comments", "diff", "artifacts"]}, "description": "threads: unresolved. artifacts: its Markdown and HTML files."},
                "includeResolved": flag,
                "artifact": {"type": ["integer", "string"], "description": "Body by number or name."},
                "cursor": text,
            })),
            &[],
            read,
        ),
        tool(
            "pull_request_list",
            "List pull requests",
            "List PRs in this thread's repository, recently updated first.",
            json!({
                "state": {"enum": ["all", "open", "closed", "merged"], "description": "Default: open."}, "involvement": {"enum": ["all", "reviewing", "authored"]},
                "query": {"type": "string", "minLength": 1, "maxLength": 200}, "limit": {"type": "integer", "minimum": 1, "maximum": 100}, "cursor": text,
            }),
            &[],
            read,
        ),
        tool(
            "pull_request_create",
            "Create pull request",
            "Push this thread's branch, or `head` when you work in another worktree, then open its PR and link it, or return its open PR.",
            json!({"head": text, "title": text, "body": {"type": "string"}, "base": text, "draft": flag, "labels": texts(25)}),
            &["title", "body"],
            edit,
        ),
        tool(
            "pull_request_update",
            "Update pull request",
            "Edit a PR's title, body, labels, or reviewers, close or reopen it, or set ready (false: back to draft).",
            on_pr(json!({
                "title": text, "body": {"type": "string"}, "ready": flag, "state": {"enum": ["open", "closed"]}, "addLabels": texts(25), "removeLabels": texts(25),
                "requestReviewers": {"type": "array", "items": text, "minItems": 1, "maxItems": 25, "description": "Logins, or org/team for a team."},
            })),
            &[],
            edit,
        ),
        tool(
            "pull_request_respond",
            "Respond on pull request",
            "Reply to, resolve, or reopen a review thread. Without reviewThreadId, comment on the PR.",
            on_pr(json!({"reviewThreadId": text, "body": text, "resolved": flag})),
            &[],
            write,
        ),
        tool(
            "pull_request_review",
            "Review pull request",
            "Submit a review: approve, request changes, or comment, with optional line comments. Approving needs expectedHeadSha (headSha in pull_request_read). Refuses if the head moved from it.",
            on_pr(
                json!({"verdict": {"enum": ["comment", "approve", "request-changes"]}, "expectedHeadSha": text, "body": {"type": "string"}, "comments": {"type": "array", "items": line, "maxItems": 50}}),
            ),
            &["verdict"],
            write,
        ),
        tool(
            "pull_request_merge",
            "Merge pull request",
            "Merge a PR. Refuses if the head moved from expectedHeadSha (headSha in pull_request_read).",
            on_pr(json!({
                "expectedHeadSha": text, "method": {"enum": ["merge", "squash", "rebase"]},
                "auto": {"type": "boolean", "description": "Merge when required checks pass."},
                "stack": {"type": "boolean", "description": "Merge this PR and every open stack layer below it, bottom first."},
            })),
            &["expectedHeadSha"],
            (false, true, false, true),
        ),
        tool(
            "ci_logs",
            "Read CI logs",
            "Read the tail of a PR's failing check logs, or one named check's.",
            on_pr(json!({"check": text, "tailLines": {"type": "integer", "minimum": 1, "maximum": 2000, "description": "Default: 200."}})),
            &[],
            read,
        ),
        tool("ci_rerun", "Re-run CI", "Re-run a PR's failing checks, or one named check.", on_pr(json!({"check": text})), &[], write),
    ]
}

/// The session's repository as its tools reach it.
pub(super) struct Desk {
    pub place: Place,
    pub reach: Reach,
}

pub(crate) fn call(app: &AppHandle, meta: &SessionMeta, tool: &str, input: Value) -> Result<Value, String> {
    let place = place(&app.state::<Mutex<Store>>(), &ForgeScope::Session(meta.id.clone()))?;
    if place.dir != std::path::Path::new(&meta.cwd) {
        return Err("The session moved to a different folder.".into());
    }
    let reach = place.reach().map_err(Blocked::message)?;
    if !reach.repo.contains('/') {
        return Err("This session's folder has no repository remote.".into());
    }
    let desk = Desk { place, reach };
    match tool {
        "link_pull_request" | "unlink_pull_request" => {
            let (number, url) = parse::<WatchTarget>(input)?.resolve(&meta.id, &desk.reach.repo, desk.reach.provider)?;
            let mut result = desk.identity(number, &url);
            let linking = tool == "link_pull_request";
            let changed = !set_link(app, &meta.id, &[number], linking)?.is_empty();
            if linking {
                result["alreadyLinked"] = json!(!changed);
            } else {
                result["wasLinked"] = json!(changed);
            }
            Ok(result)
        }
        "link_pull_requests" => {
            let input: Links = parse(input)?;
            own_thread(&input.thread_id, meta)?;
            let (mut numbers, mut invalid) = (Vec::new(), Vec::new());
            for url in input.urls {
                match (WatchTarget { url: Some(url.clone()), ..WatchTarget::default() }).resolve(&meta.id, &desk.reach.repo, desk.reach.provider) {
                    Ok((number, _)) if !numbers.contains(&number) => numbers.push(number),
                    Ok(_) => {}
                    Err(_) => invalid.push(url),
                }
            }
            let linked = set_link(app, &meta.id, &numbers, true)?;
            let already: Vec<u64> = numbers.into_iter().filter(|number| !linked.contains(number)).collect();
            let mut result = json!({"linkedCount": linked.len(), "linked": desk.numbers(&linked), "alreadyLinked": desk.numbers(&already)});
            if !invalid.is_empty() {
                result["invalidUrls"] = json!(invalid);
            }
            Ok(result)
        }
        "unlink_pull_requests" => {
            let input: States = parse(input)?;
            own_thread(&input.thread_id, meta)?;
            if input.states.is_empty() {
                return Err("Name the states to unlink.".into());
            }
            let all = desk.linked(meta);
            let mut unlinked = Vec::new();
            for state in &input.states {
                let numbers: Vec<u64> = all.iter().filter(|(_, item)| item.as_ref().is_ok_and(|item| lower(&item["state"]) == *state)).map(|(number, _)| *number).collect();
                let gone = set_link(app, &meta.id, &numbers, false)?;
                if !gone.is_empty() {
                    let mut group = desk.numbers(&gone);
                    group[0]["state"] = json!(state);
                    unlinked.push((gone.len(), group[0].clone()));
                }
            }
            let count: usize = unlinked.iter().map(|(count, _)| count).sum();
            Ok(json!({"unlinkedCount": count, "remaining": all.len() - count, "unlinked": unlinked.into_iter().map(|(_, group)| group).collect::<Vec<_>>()}))
        }
        "list_thread_pull_requests" => {
            let input: States = parse(input)?;
            own_thread(&input.thread_id, meta)?;
            let watched = watch::states(&desk.place.root);
            Ok(desk.thread_list(meta, &input.states, |number| watched.iter().any(|state| state.session == meta.id && state.number == number)))
        }
        "write_pull_request_guides" => desk.write_guides(&meta.id, parse(input)?),
        "read_pull_request_guide" => desk.read_guide(&meta.id, &parse(input)?),
        "pull_request_create" => create(app, meta, &desk, parse(input)?),
        _ => desk.call(tool, input),
    }
}

fn parse<T: DeserializeOwned>(input: Value) -> Result<T, String> {
    serde_json::from_value(if input.is_null() { json!({}) } else { input }).map_err(|error| format!("Invalid input: {error}."))
}

fn own_thread(thread: &Option<String>, meta: &SessionMeta) -> Result<(), String> {
    if thread.as_deref().is_some_and(|id| id != meta.id) { Err("Use this thread's own id, or leave threadId out.".into()) } else { Ok(()) }
}

/// Links or unlinks the pull requests, and returns those it changed.
fn set_link(app: &AppHandle, id: &str, numbers: &[u64], linking: bool) -> Result<Vec<u64>, String> {
    let state = app.state::<Mutex<Store>>();
    let mut changed = Vec::new();
    for number in numbers {
        let key = ("pr".to_string(), *number);
        let was = state.lock().unwrap().session(id).ok_or("The session closed.")?.links.contains(&key);
        if was == linking {
            continue;
        }
        if linking {
            link(&mut state.lock().unwrap(), id, PRS, *number)?;
        } else {
            super::unlink_session(app.state(), id.to_string(), PRS, *number)?;
        }
        changed.push(*number);
    }
    if !changed.is_empty() {
        _ = app.emit("forge-links-changed", id);
    }
    Ok(changed)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Links {
    thread_id: Option<String>,
    urls: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct States {
    thread_id: Option<String>,
    #[serde(default)]
    states: Vec<String>,
}

/// The pull request a tool works on; without a number, that of the thread's branch.
#[derive(Default, Deserialize)]
#[serde(default)]
struct OnPr {
    number: Option<u64>,
    repository: Option<String>,
}

/// The fields of `OnPr` taken off, so what is left can refuse what it does not know.
fn split<T: DeserializeOwned>(mut input: Value) -> Result<(OnPr, T), String> {
    let mut on = json!({});
    if let Some(fields) = input.as_object_mut() {
        for key in ["number", "repository"] {
            if let Some(value) = fields.remove(key) {
                on[key] = value;
            }
        }
    }
    Ok((parse(on)?, parse(input)?))
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Read {
    include: Vec<String>,
    include_resolved: bool,
    artifact: Option<Value>,
    cursor: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct List {
    state: String,
    involvement: String,
    query: String,
    limit: Option<u32>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Create {
    head: Option<String>,
    title: String,
    body: String,
    #[serde(default)]
    base: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    labels: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Edit {
    title: Option<String>,
    body: Option<String>,
    ready: Option<bool>,
    state: Option<String>,
    add_labels: Vec<String>,
    remove_labels: Vec<String>,
    request_reviewers: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Respond {
    review_thread_id: Option<String>,
    body: Option<String>,
    resolved: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Review {
    verdict: String,
    expected_head_sha: Option<String>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    comments: Vec<LineComment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LineComment {
    path: String,
    line: u32,
    start_line: Option<u32>,
    #[serde(default)]
    side: String,
    body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Merge {
    expected_head_sha: String,
    method: Option<String>,
    #[serde(default)]
    auto: bool,
    #[serde(default)]
    stack: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Checks {
    check: Option<String>,
    tail_lines: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Guides {
    pull_requests: Vec<WatchTarget>,
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

fn lower(value: &Value) -> String {
    match text(value) {
        "" => "open".into(),
        state => state.to_lowercase(),
    }
}

/// At most `most` bytes of `text`, cut between characters, with a note when something was left out.
fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_string();
    }
    format!("{}\n[{} more bytes left out]", &text[..text.floor_char_boundary(most)], text.len() - text.floor_char_boundary(most))
}

/// A page's cursor names what it is of and the head it was read at, so a moved pull request is not read half and half.
fn cursor(kind: &str, offset: usize, head: &str) -> String {
    format!("{kind}:{offset}:{head}")
}

fn page_of(cursor: &str) -> Result<(&str, usize, &str), String> {
    let mut parts = cursor.splitn(3, ':');
    match (parts.next(), parts.next().and_then(|offset| offset.parse().ok()), parts.next()) {
        (Some(kind), Some(offset), Some(head)) => Ok((kind, offset, head)),
        _ => Err(BAD_CURSOR.into()),
    }
}

fn checks_state(item: &Value) -> Value {
    let (running, passed, failed) = forge::tally(&item["statusCheckRollup"]);
    match (running, passed, failed) {
        (0, 0, 0) => Value::Null,
        (_, _, 1..) => json!("failing"),
        (1.., _, _) => json!("pending"),
        _ => json!("passing"),
    }
}

fn mergeability(item: &Value) -> &'static str {
    match (text(&item["mergeable"]), text(&item["mergeStateStatus"])) {
        ("CONFLICTING", _) | (_, "DIRTY") => "conflicting",
        ("MERGEABLE", _) | (_, "CLEAN" | "HAS_HOOKS" | "UNSTABLE" | "BEHIND") => "mergeable",
        _ => "unknown",
    }
}

fn or_null(text: &str) -> Value {
    if text.is_empty() { Value::Null } else { json!(text) }
}

impl Desk {
    fn identity(&self, number: u64, url: &str) -> Value {
        let (host, repository) = self.reach.repo.split_once('/').unwrap_or_default();
        json!({"host": host, "repository": repository, "number": number, "url": url})
    }

    fn numbers(&self, numbers: &[u64]) -> Value {
        let (host, repository) = self.reach.repo.split_once('/').unwrap_or_default();
        if numbers.is_empty() { json!([]) } else { json!([{"host": host, "repository": repository, "numbers": numbers}]) }
    }

    fn url(&self, number: u64) -> Result<String, String> {
        WatchTarget { number: Some(number), ..WatchTarget::default() }.resolve("", &self.reach.repo, self.reach.provider).map(|(_, url)| url)
    }

    fn cli(&self) -> &Cli {
        &self.reach.cli
    }

    /// The pull requests of `branch`, open ones first and then the newest.
    fn of_branch(&self, branch: &str, open: bool) -> Result<Vec<Value>, String> {
        let mut found: Vec<Value> = match self.reach.provider {
            Provider::Github => {
                let head = format!("--head={branch}");
                let args = ["pr", "list", &head, "--state", if open { "open" } else { "all" }, "--limit", "30", "--json", "number,state,url,headRefName,isCrossRepository"];
                self.cli().json(Program::Gh, &self.place.dir, &args)?.as_array().cloned().unwrap_or_default()
            }
            _ => self.reach.list(&self.place.dir, PRS, &ForgeQuery { state: if open { "open" } else { "all" }.into(), ..ForgeQuery::default() })?,
        };
        // A fork may use the same branch name for something else.
        found.retain(|item| item["headRefName"] == branch && item["isCrossRepository"] != true && (!open || lower(&item["state"]) == "open"));
        found.sort_by_key(|item| (lower(&item["state"]) != "open", std::cmp::Reverse(item["number"].as_u64())));
        Ok(found)
    }

    fn number(&self, on: &OnPr) -> Result<u64, String> {
        let slug = self.reach.repo.split_once('/').map_or("", |(_, slug)| slug);
        if on.repository.as_deref().is_some_and(|name| !name.eq_ignore_ascii_case(slug)) {
            return Err(format!("These tools work on this thread's repository, {slug}. Leave repository out."));
        }
        match on.number {
            Some(0) => Err("Provide a positive pull request number.".into()),
            Some(number) => Ok(number),
            None => {
                let branch = super::run::git(self.cli(), &self.place.dir, &["branch", "--show-current"])?;
                let found = if branch.is_empty() { Vec::new() } else { self.of_branch(&branch, false)? };
                found.first().and_then(|item| item["number"].as_u64()).ok_or_else(|| "This thread's branch has no known PR. Pass number, or open one with pull_request_create.".into())
            }
        }
    }

    fn call(&self, tool: &str, input: Value) -> Result<Value, String> {
        match tool {
            "pull_request_read" => {
                let (on, read) = split(input)?;
                self.read(self.number(&on)?, read)
            }
            "pull_request_list" => self.list(parse(input)?),
            "pull_request_update" => {
                let (on, edit) = split(input)?;
                self.update(self.number(&on)?, edit)
            }
            "pull_request_respond" => {
                let (on, respond) = split(input)?;
                self.respond(self.number(&on)?, respond)
            }
            "pull_request_review" => {
                let (on, review) = split(input)?;
                self.review(self.number(&on)?, review)
            }
            "pull_request_merge" => {
                let (on, merge) = split(input)?;
                self.merge(self.number(&on)?, merge)
            }
            "ci_logs" | "ci_rerun" => {
                let (on, checks) = split(input)?;
                self.ci(self.number(&on)?, checks, tool == "ci_rerun")
            }
            _ => Err("Unknown pull request tool.".into()),
        }
    }

    fn full(&self, number: u64) -> Result<(Value, String), String> {
        if self.reach.provider == Provider::Forgejo {
            return Ok((forgejo::item(&self.reach, &self.place.dir, PRS, number)?, String::new()));
        }
        pr::read(self.cli(), &self.place.dir, self.reach.provider, PRS, number)
    }

    fn read(&self, number: u64, input: Read) -> Result<Value, String> {
        if let Some(unknown) = input.include.iter().find(|part| !["body", "checks", "threads", "comments", "diff", "artifacts"].contains(&part.as_str())) {
            return Err(format!("No section {unknown}."));
        }
        let (item, patch) = self.full(number)?;
        let head = text(&item["headRefOid"]);
        let page = input.cursor.as_deref().map(page_of).transpose()?;
        if page.is_some_and(|(_, _, at)| at != head) {
            return Err("The PR changed since that page. Read it again without a cursor.".into());
        }
        let includes = |part: &str| input.include.iter().any(|name| name == part);
        let rollup = item["statusCheckRollup"].as_array().cloned().unwrap_or_default();
        let concluded = |word: &str| rollup.iter().filter(|check| check["conclusion"] == word).count();
        let (running, passed, _) = forge::tally(&item["statusCheckRollup"]);
        let (skipped, neutral) = (concluded("SKIPPED"), concluded("NEUTRAL"));
        let failed: Vec<&str> = rollup.iter().filter(|check| forge::outcome(check) == Outcome::Failed).map(forge::check_name).collect();
        let threads = item["threads"].as_array().cloned().unwrap_or_default();
        let url = Some(text(&item["url"])).filter(|url| forge::is_web(url)).map_or_else(|| self.url(number), |url| Ok(url.into()))?;
        let mut result = self.identity(number, &url);
        let fields = result.as_object_mut().unwrap();
        fields.extend(
            json!({
                "title": item["title"], "state": lower(&item["state"]), "isDraft": item["isDraft"] == true, "author": or_null(text(&item["author"]["login"])),
                "headBranch": item["headRefName"], "baseBranch": item["baseRefName"], "headSha": or_null(head), "mergeability": mergeability(&item),
                "behindBy": null, "autoMergeEnabled": !item["autoMergeRequest"].is_null(),
                "checks": {"passed": passed.saturating_sub(skipped + neutral), "skipped": skipped, "neutral": neutral, "pending": running, "failed": failed},
                "unresolvedThreads": threads.iter().filter(|thread| thread["isResolved"] != true).count(),
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        // The host is asked for the first hundred.
        if threads.len() >= 100 {
            fields.insert("unresolvedThreadsTruncated".into(), json!(true));
        }
        if includes("body") {
            fields.insert("body".into(), json!(cut(text(&item["body"]), PAGE)));
        }
        if includes("checks") {
            let runs: Vec<Value> = rollup
                .iter()
                .map(|check| {
                    let status = match (forge::outcome(check), text(&check["conclusion"])) {
                        (_, "SKIPPED") => "skipped",
                        (_, "NEUTRAL") => "neutral",
                        (Outcome::Passed, _) => "passed",
                        (Outcome::Failed, _) => "failed",
                        (Outcome::Running, _) => "pending",
                    };
                    json!({"name": forge::check_name(check), "status": status, "description": check["description"], "url": or_null(forge::check_url(check))})
                })
                .collect();
            fields.insert("checkRuns".into(), json!(runs));
        }
        let asked = |part: &str| match page {
            Some((kind, _, _)) => kind == part || (kind.starts_with("talk") && kind.contains(part)),
            None => includes(part),
        };
        let offset = page.map_or(0, |(_, offset, _)| offset);
        let (with_threads, with_comments) = (asked("threads"), asked("comments"));
        if with_threads || with_comments {
            let resolved = input.include_resolved || page.is_some_and(|(kind, _, _)| kind.contains("resolved"));
            let kind = format!("talk{}{}{}", if with_threads { "-threads" } else { "" }, if with_comments { "-comments" } else { "" }, if resolved { "-resolved" } else { "" });
            fields.insert("conversation".into(), conversation(&item, &threads, (with_threads, with_comments, resolved), (&kind, offset, head)));
        }
        if asked("diff") {
            if patch.is_empty() && self.reach.provider == Provider::Forgejo {
                return Err("Agent cannot read a diff from Forgejo yet. Fetch the branch and use git diff.".into());
            }
            if offset > patch.len() || !patch.is_char_boundary(offset) {
                return Err(BAD_CURSOR.into());
            }
            let end = patch.floor_char_boundary(offset + PAGE);
            // A page ends with a whole line, unless one line alone is longer.
            let end = if end < patch.len() { patch[offset..end].rfind('\n').map_or(end, |at| offset + at + 1) } else { end };
            let more = end < patch.len();
            fields.insert("diff".into(), json!({"patch": &patch[offset..end], "truncated": more, "nextCursor": more.then(|| cursor("diff", end, head))}));
        }
        if includes("artifacts") || input.artifact.is_some() {
            let names = pr::artifacts(&item);
            let picked = match &input.artifact {
                Some(Value::Number(number)) => number.as_u64().and_then(|at| names.get((at as usize).checked_sub(1)?)),
                Some(Value::String(name)) => names.iter().find(|each| *each == name),
                _ => None,
            };
            if input.artifact.is_some() && picked.is_none() {
                return Err("This PR has no such artifact.".into());
            }
            let mut items = Vec::new();
            for (at, name) in names.iter().enumerate() {
                let kind = if name.to_lowercase().ends_with(".html") || name.to_lowercase().ends_with(".htm") { "text/html" } else { "text/markdown" };
                let mut row = json!({"number": at + 1, "name": name, "type": kind, "commitSha": or_null(head), "updatedAt": item["updatedAt"]});
                if picked == Some(name) {
                    let body = pr::ci(self.cli(), &self.place.dir, self.reach.provider, number, pr::ForgeCiAction::Artifact { path: name.clone() })?;
                    if body.len() > PAGE {
                        row["truncated"] = json!(true);
                    }
                    row["body"] = json!(cut(&body, PAGE));
                }
                items.push(row);
            }
            fields.insert("artifacts".into(), json!({"items": items, "nextCursor": null}));
        }
        Ok(result)
    }

    fn list(&self, input: List) -> Result<Value, String> {
        let limit = input.limit.unwrap_or(30).clamp(1, 100) as usize;
        let offset = match input.cursor.as_deref().map(page_of).transpose()? {
            None => 0,
            Some(("list", offset, _)) if offset <= 400 => offset,
            Some(_) => return Err(BAD_CURSOR.into()),
        };
        let github = self.reach.provider == Provider::Github;
        let mut query = ForgeQuery { state: input.state, search: input.query, limit: (offset + limit + 1) as u32, ..ForgeQuery::default() };
        match (input.involvement.as_str(), github) {
            ("" | "all", _) => {}
            ("authored", true) => query.author = "@me".into(),
            ("reviewing", true) => query.search = format!("{} review-requested:@me", query.search).trim().to_string(),
            (_, false) => return Err(format!("Agent cannot filter {} by involvement yet.", self.reach.provider.label())),
            (other, _) => return Err(format!("No involvement {other}: it is all, reviewing or authored.")),
        }
        if github {
            query.search = format!("{} sort:updated-desc", query.search).trim().to_string();
        }
        let mut listed = self.reach.list(&self.place.dir, PRS, &query)?;
        if !github {
            listed.sort_by(|a, b| text(&b["updatedAt"]).cmp(text(&a["updatedAt"])));
        }
        let more = listed.len() > offset + limit;
        let rows: Vec<Value> = listed
            .iter()
            .skip(offset)
            .take(limit)
            .map(|item| {
                let review = match text(&item["reviewDecision"]) {
                    "APPROVED" => json!("approved"),
                    "CHANGES_REQUESTED" => json!("changes-requested"),
                    "REVIEW_REQUIRED" => json!("review-required"),
                    _ => Value::Null,
                };
                json!({"number": item["number"], "title": item["title"], "url": item["url"], "author": or_null(text(&item["author"]["login"])), "headBranch": item["headRefName"], "baseBranch": item["baseRefName"],
                    "state": lower(&item["state"]), "isDraft": item["isDraft"] == true, "reviewDecision": review, "checksState": checks_state(item), "updatedAt": item["updatedAt"]})
            })
            .collect();
        Ok(json!({"pullRequests": rows, "truncated": more, "nextCursor": more.then(|| cursor("list", offset + limit, ""))}))
    }

    /// Does `action` for the agent. What the page confirms with a button, the agent's permission mode decided already.
    fn act(&self, number: u64, mut action: impl FnMut() -> ForgeAction) -> Result<String, String> {
        let mut once =
            |confirm: Option<&str>| pr::act(pr::Site { cli: self.cli(), dir: &self.place.dir, provider: self.reach.provider, settings: &self.reach.settings }, PRS, number, action(), confirm);
        let mut outcome = once(None)?;
        if let Some(confirm) = &outcome.confirm {
            outcome = once(Some(&confirm.token))?;
        }
        if outcome.done { Ok(outcome.message) } else { Err("The PR changed while this ran. Read it again. Nothing was changed.".into()) }
    }

    fn update(&self, number: u64, edit: Edit) -> Result<Value, String> {
        if edit.title.as_deref().is_some_and(|title| title.trim().is_empty()) {
            return Err("A PR needs a title.".into());
        }
        let mut actions: Vec<Box<dyn Fn() -> ForgeAction>> = Vec::new();
        if let Some(title) = edit.title {
            actions.push(Box::new(move || ForgeAction::Rename { title: title.trim().into() }));
        }
        if let Some(body) = edit.body {
            actions.push(Box::new(move || ForgeAction::SetBody { body: body.clone() }));
        }
        for name in edit.add_labels {
            actions.push(Box::new(move || ForgeAction::AddLabel { name: name.clone() }));
        }
        for name in edit.remove_labels {
            actions.push(Box::new(move || ForgeAction::RemoveLabel { name: name.clone() }));
        }
        for login in edit.request_reviewers {
            actions.push(Box::new(move || ForgeAction::AddReviewer { login: login.clone() }));
        }
        // Reopened before it is made ready, closed after everything else.
        match edit.state.as_deref() {
            Some("open") => actions.insert(0, Box::new(|| ForgeAction::Reopen)),
            Some("closed") | None => {}
            Some(other) => return Err(format!("No state {other}: it is open or closed.")),
        }
        if let Some(ready) = edit.ready {
            actions.push(Box::new(move || if ready { ForgeAction::Ready } else { ForgeAction::Draft }));
        }
        if edit.state.as_deref() == Some("closed") {
            actions.push(Box::new(|| ForgeAction::Close { reason: String::new() }));
        }
        if actions.is_empty() {
            return Err("Nothing to change. Pass a title, body, label, reviewer, ready or state.".into());
        }
        let mut done: Vec<String> = Vec::new();
        for action in &actions {
            match self.act(number, action) {
                Ok(message) => done.push(message),
                Err(error) if done.is_empty() => return Err(error),
                Err(error) => return Err(format!("{error} Already done: {}", done.join(" "))),
            }
        }
        Ok(self.identity(number, &self.url(number)?))
    }

    fn respond(&self, number: u64, input: Respond) -> Result<Value, String> {
        let body = input.body.as_deref().map(str::trim).filter(|body| !body.is_empty());
        let Some(thread) = input.review_thread_id else {
            if input.resolved.is_some() {
                return Err("Only a review thread is resolved. Pass its reviewThreadId.".into());
            }
            let body = body.ok_or("Write the comment in body.")?;
            self.act(number, || ForgeAction::Comment { body: body.into() })?;
            let mut result = self.identity(number, &self.url(number)?);
            (result["replied"], result["resolved"]) = (json!(true), Value::Null);
            return Ok(result);
        };
        if body.is_none() && input.resolved.is_none() {
            return Err("Pass a body to reply, or resolved to resolve or reopen the thread.".into());
        }
        // An id names a thread of any pull request on the host, so only one of this pull request is taken.
        let (item, _) = self.full(number)?;
        if !item["threads"].as_array().into_iter().flatten().any(|each| each["id"] == thread.as_str()) {
            return Err(format!("#{number} has no review thread {thread}."));
        }
        if let Some(body) = body {
            self.act(number, || ForgeAction::Reply { thread: thread.clone(), body: body.into() })?;
        }
        if let Some(resolved) = input.resolved {
            let settle = || if resolved { ForgeAction::Resolve { thread: thread.clone() } } else { ForgeAction::Unresolve { thread: thread.clone() } };
            self.act(number, settle).map_err(|error| if body.is_some() { format!("The reply was sent, but: {error}") } else { error })?;
        }
        let mut result = self.identity(number, &self.url(number)?);
        (result["replied"], result["resolved"]) = (json!(body.is_some()), json!(input.resolved));
        Ok(result)
    }

    /// Refuses when the head is not the commit the agent read.
    fn at_head(&self, number: u64, seen: &str, undone: &str) -> Result<(), String> {
        let now = pr::same_head(self.cli(), &self.place.dir, self.reach.provider, number, "", "")?;
        let head = text(&now["headRefOid"]);
        if head.is_empty() {
            return Err(format!("The host did not report the PR's head. {undone}"));
        }
        if head != seen { Err(format!("The PR's head moved from {seen} to {head}. {undone} Read it again first.")) } else { Ok(()) }
    }

    fn review(&self, number: u64, input: Review) -> Result<Value, String> {
        if input.verdict == "approve" && input.expected_head_sha.is_none() {
            return Err("Approving needs expectedHeadSha: headSha in pull_request_read.".into());
        }
        if input.verdict != "approve" && input.body.trim().is_empty() && input.comments.is_empty() {
            return Err("Write the review's body or a line comment.".into());
        }
        if input.comments.len() > 50 {
            return Err("At most 50 line comments go with one review.".into());
        }
        if input.comments.iter().any(|comment| comment.line == 0 || comment.start_line.is_some_and(|start| start == 0 || start > comment.line)) {
            return Err("startLine is at or above line, and lines count from 1.".into());
        }
        if let Some(seen) = &input.expected_head_sha {
            self.at_head(number, seen, "No review was sent.")?;
        }
        let head = input.expected_head_sha.clone().unwrap_or_default();
        let comments = || {
            input
                .comments
                .iter()
                .map(|comment| ForgeLineComment {
                    path: comment.path.clone(),
                    line: comment.line,
                    start_line: comment.start_line.filter(|start| *start < comment.line),
                    side: comment.side.clone(),
                    body: comment.body.clone(),
                })
                .collect()
        };
        self.act(number, || ForgeAction::Review { verdict: input.verdict.clone(), body: input.body.clone(), comments: comments(), head: head.clone() })?;
        Ok(self.identity(number, &self.url(number)?))
    }

    fn merge(&self, number: u64, input: Merge) -> Result<Value, String> {
        self.at_head(number, &input.expected_head_sha, "Nothing was merged.")?;
        let method = input.method.unwrap_or_else(|| settings::merge_method(&self.reach.settings, &self.reach.repo));
        let note = if input.stack {
            if input.auto {
                return Err("A stack merges now, layer by layer. Leave auto out. Nothing was merged.".into());
            }
            if self.reach.provider != Provider::Github {
                return Err(format!("Stacks are a GitHub feature; {} has none in Agent. Nothing was merged.", self.reach.provider.label()));
            }
            let run = |confirm: Option<&str>| stack::run(self.cli(), &self.place.dir, number, ForgeStackAction::Merge, &method, confirm);
            let asked = run(None)?;
            let outcome = match &asked.confirm {
                Some(confirm) => run(Some(&confirm.token))?,
                None => asked,
            };
            if !outcome.done {
                return Err(if outcome.message.is_empty() { "The stack changed while this ran. Read it again. Nothing was merged.".into() } else { outcome.message });
            }
            outcome.message
        } else {
            let (method, head) = (&method, &input.expected_head_sha);
            self.act(number, || ForgeAction::Merge { method: method.clone(), auto: input.auto, head: head.clone() })?
        };
        let now = pr::list_one(self.cli(), &self.place.dir, self.reach.provider, PRS, number).ok();
        let mut result = self.identity(number, &self.url(number)?);
        result["state"] = now.map_or(Value::Null, |now| json!(lower(&now["state"])));
        result["note"] = json!(note);
        Ok(result)
    }

    fn ci(&self, number: u64, input: Checks, rerun: bool) -> Result<Value, String> {
        if rerun && input.tail_lines.is_some() {
            return Err("tailLines is for ci_logs.".into());
        }
        let tail = input.tail_lines.unwrap_or(200).clamp(1, 2000);
        let now = if self.reach.provider == Provider::Forgejo { self.full(number)?.0 } else { pr::list_one(self.cli(), &self.place.dir, self.reach.provider, PRS, number)? };
        let rollup = now["statusCheckRollup"].as_array().cloned().unwrap_or_default();
        let picked: Vec<&Value> = match &input.check {
            Some(name) => rollup.iter().filter(|check| forge::check_name(check) == name).collect(),
            None => rollup.iter().filter(|check| forge::outcome(check) == Outcome::Failed).collect(),
        };
        if picked.is_empty() {
            return Err(match &input.check {
                Some(name) => format!("#{number} has no check {name}. Its checks: {}.", rollup.iter().map(forge::check_name).collect::<Vec<_>>().join(", ")),
                None => format!("#{number} has no failing check."),
            });
        }
        let named = input.check.is_some();
        let mut done: HashMap<String, Result<(), String>> = HashMap::new();
        let checks: Vec<Value> = picked
            .iter()
            .enumerate()
            .map(|(at, check)| {
                let (name, url) = (forge::check_name(check), forge::check_url(check));
                let run = if self.reach.provider == Provider::Github { pr::run_of(url) } else { None };
                let elsewhere = "This check did not run on GitHub Actions. Open its page.";
                if rerun {
                    let result = match &run {
                        None => Err(elsewhere.to_string()),
                        Some((run, job)) => {
                            // Two failing jobs of one run start again together.
                            let args = match (named, job) {
                                (true, Some(job)) => vec!["run".into(), "rerun".into(), format!("--job={job}")],
                                _ => vec!["run".to_string(), "rerun".into(), run.clone(), "--failed".into()],
                            };
                            done.entry(args.join(" ")).or_insert_with(|| self.cli().text(Program::Gh, &self.place.dir, &args.iter().map(String::as_str).collect::<Vec<_>>(), WRITE).map(drop)).clone()
                        }
                    };
                    return json!({"name": name, "rerun": result.is_ok(), "detail": result.err()});
                }
                let log = match &run {
                    None => Err(elsewhere.to_string()),
                    Some(_) if at >= 10 => Err("Only the first ten logs are read. Name this check to read its log.".to_string()),
                    Some((run, job)) => {
                        let job = job.as_ref().map(|job| format!("--job={job}"));
                        let failed = forge::outcome(check) == Outcome::Failed;
                        let args = ["run", "view", job.as_deref().unwrap_or(run), if failed { "--log-failed" } else { "--log" }];
                        self.cli().text(Program::Gh, &self.place.dir, &args, WRITE)
                    }
                };
                match log {
                    Ok(log) if log.trim().is_empty() => json!({"name": name, "url": or_null(url), "log": null, "truncated": false, "detail": "The run has no log yet, or it is no longer kept."}),
                    Ok(log) => {
                        let (log, cut) = last_lines(&log, tail);
                        json!({"name": name, "url": or_null(url), "log": log, "truncated": cut, "detail": null})
                    }
                    Err(error) => json!({"name": name, "url": or_null(url), "log": null, "truncated": false, "detail": error}),
                }
            })
            .collect();
        let mut result = self.identity(number, &self.url(number)?);
        result["checks"] = json!(checks);
        Ok(result)
    }

    /// The thread's linked pull requests, each as the host has it now.
    fn linked(&self, meta: &SessionMeta) -> Vec<(u64, Result<Value, String>)> {
        let numbers: Vec<u64> = meta.links.iter().filter(|(kind, _)| kind == "pr").map(|(_, number)| *number).collect();
        let read = |number: u64| match self.reach.provider {
            Provider::Github => self.cli().json(Program::Gh, &self.place.dir, &["pr", "view", &number.to_string(), "--json", "number,title,state,url,headRefName,baseRefName,isDraft"]),
            Provider::Forgejo => forgejo::item(&self.reach, &self.place.dir, PRS, number),
            provider => pr::list_one(self.cli(), &self.place.dir, provider, PRS, number),
        };
        let mut all = Vec::new();
        for some in numbers.chunks(8) {
            std::thread::scope(|scope| {
                let reads: Vec<_> = some.iter().map(|number| (*number, scope.spawn(move || read(*number)))).collect();
                all.extend(reads.into_iter().map(|(number, read)| (number, read.join().unwrap_or_else(|_| Err("The host was not read.".into())))));
            });
        }
        all
    }

    fn thread_list(&self, meta: &SessionMeta, states: &[String], watching: impl Fn(u64) -> bool) -> Value {
        let all = self.linked(meta);
        let known: Vec<Value> = all.iter().filter_map(|(_, item)| item.as_ref().ok().cloned()).collect();
        let mut chains: Vec<Vec<u64>> = Vec::new();
        for item in &known {
            let chain = forge::stack(&known, item["number"].as_u64().unwrap_or_default());
            if chain.len() > 1 && !chains.contains(&chain) {
                chains.push(chain);
            }
        }
        let rows: Vec<Value> = all
            .iter()
            .filter(|(_, item)| states.is_empty() || item.as_ref().is_ok_and(|item| states.contains(&lower(&item["state"]))))
            .map(|(number, item)| {
                let mut row = self.identity(*number, &self.url(*number).unwrap_or_default());
                let item = item.as_ref().ok();
                let get = |key: &str| item.map_or(Value::Null, |item| item[key].clone());
                row["watching"] = json!(watching(*number));
                row["state"] = item.map_or(Value::Null, |item| json!(lower(&item["state"])));
                (row["title"], row["headBranch"], row["baseBranch"], row["isDraft"]) = (get("title"), get("headRefName"), get("baseRefName"), get("isDraft"));
                let chain = chains.iter().find(|chain| chain.contains(number));
                row["stack"] = chain.map_or(Value::Null, |chain| json!({"kind": "derived", "position": chain.iter().position(|each| each == number).unwrap_or_default() + 1, "size": chain.len()}));
                row
            })
            .collect();
        json!({"pullRequests": rows, "chains": chains.iter().map(|chain| json!({"kind": "derived", "numbers": chain})).collect::<Vec<_>>(), "nextCursor": null})
    }

    fn guide_key(&self, number: u64) -> GuideKey {
        (self.place.root.clone(), self.reach.repo.clone(), number)
    }

    fn head(&self, number: u64) -> Result<String, String> {
        let now = pr::same_head(self.cli(), &self.place.dir, self.reach.provider, number, "", "")?;
        Some(text(&now["headRefOid"]).to_string()).filter(|head| !head.is_empty()).ok_or_else(|| "The host did not report the PR's head.".into())
    }

    fn write_guides(&self, thread: &str, input: Guides) -> Result<Value, String> {
        if input.pull_requests.is_empty() || input.pull_requests.len() > 20 {
            return Err("Name 1 to 20 pull requests.".into());
        }
        let targets = input.pull_requests.iter().map(|target| target.resolve(thread, &self.reach.repo, self.reach.provider)).collect::<Result<Vec<_>, _>>()?;
        let (mut rows, mut started) = (Vec::new(), Vec::new());
        for (number, url) in targets {
            let mut row = self.identity(number, &url);
            (row["outcome"], row["detail"]) = match self.head(number) {
                Err(error) => (json!("failed"), json!(error)),
                Ok(head) => {
                    let mut all = guides().lock().unwrap();
                    let guide = all.entry(self.guide_key(number)).or_default();
                    if guide.run.as_ref().is_some_and(|run| run.running && run.head == head) {
                        (json!("running"), Value::Null)
                    } else {
                        guide.run = Some(GuideRun { head: head.clone(), running: true, error: None });
                        started.push((number, head));
                        (json!("started"), Value::Null)
                    }
                }
            };
            rows.push(row);
        }
        // Each reads a copy of the repository with its own reviewer, so two run at a time.
        let (place, repo) = (self.place.clone(), self.reach.repo.clone());
        std::thread::spawn(move || {
            for pair in started.chunks(2) {
                std::thread::scope(|scope| {
                    for (number, head) in pair {
                        let (place, repo) = (&place, &repo);
                        scope.spawn(move || keep_guide(place, repo, *number, head, guide::write(place, *number, Some(head))));
                    }
                });
            }
        });
        Ok(json!({"guides": rows}))
    }

    fn read_guide(&self, thread: &str, target: &WatchTarget) -> Result<Value, String> {
        let (number, url) = target.resolve(thread, &self.reach.repo, self.reach.provider)?;
        let head = self.head(number).ok();
        let all = guides().lock().unwrap();
        let guide = all.get(&self.guide_key(number));
        let written = guide.and_then(|guide| guide.written.as_ref());
        let mut result = self.identity(number, &url);
        result["stale"] = json!(written.is_some_and(|(at, _)| head.as_ref().is_some_and(|head| head != at)));
        result["guide"] = written.map_or(Value::Null, |(head, stops)| json!({"headSha": head, "stops": stops}));
        result["run"] = guide.and_then(|guide| guide.run.as_ref()).map_or(
            Value::Null,
            |run| json!({"headSha": run.head, "state": match (run.running, &run.error) { (true, _) => "running", (_, Some(_)) => "failed", _ => "completed" }, "detail": run.error}),
        );
        result["currentHeadSha"] = json!(head);
        Ok(result)
    }
}

/// The last `most` lines of a log and whether more came before them, within what one answer holds.
fn last_lines(log: &str, most: usize) -> (String, bool) {
    let lines: Vec<&str> = log.lines().collect();
    let mut from = lines.len().saturating_sub(most);
    let mut size: usize = lines[from..].iter().map(|line| line.len() + 1).sum();
    while size > PAGE && from + 1 < lines.len() {
        size -= lines[from].len() + 1;
        from += 1;
    }
    (cut(&lines[from..].join("\n"), PAGE), from > 0)
}

fn conversation(item: &Value, threads: &[Value], (with_threads, with_comments, resolved): (bool, bool, bool), (kind, offset, head): (&str, usize, &str)) -> Value {
    let comment = |each: &Value| json!({"author": or_null(text(&each["author"]["login"])), "body": cut(text(&each["body"]), BODY), "createdAt": each["createdAt"]});
    let mut entries: Vec<(bool, Value)> = Vec::new();
    if with_threads {
        for thread in threads.iter().filter(|thread| resolved || thread["isResolved"] != true) {
            let said = thread["comments"]["nodes"].as_array().cloned().unwrap_or_default();
            entries.push((
                true,
                json!({"id": thread["id"], "path": thread["path"], "line": thread["line"], "isResolved": thread["isResolved"] == true, "isOutdated": thread["isOutdated"] == true || thread["line"].is_null(),
                    "comments": said.iter().map(comment).collect::<Vec<_>>(), "moreComments": said.len() >= 50}),
            ));
        }
    }
    if with_comments {
        let mut said: Vec<Value> = item["comments"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|each| {
                let mut row = comment(each);
                (row["id"], row["kind"], row["path"], row["reviewState"]) = (each["id"].clone(), json!("issue-comment"), Value::Null, Value::Null);
                row
            })
            .collect();
        said.extend(item["reviews"].as_array().into_iter().flatten().filter(|review| !text(&review["body"]).trim().is_empty() || review["state"] != "COMMENTED").map(|review| {
            let mut row = comment(review);
            (row["id"], row["kind"], row["path"], row["reviewState"]) = (review["id"].clone(), json!("review"), Value::Null, review["state"].clone());
            row["createdAt"] = review["submittedAt"].clone();
            row
        }));
        said.sort_by(|a, b| text(&a["createdAt"]).cmp(text(&b["createdAt"])));
        entries.extend(said.into_iter().map(|row| (false, row)));
    }
    let (mut size, mut end) = (0, offset.min(entries.len()));
    let start = end;
    while end < entries.len() && end - start < 50 {
        size += entries[end].1.to_string().len();
        if size > PAGE && end > start {
            break;
        }
        end += 1;
    }
    let more = end < entries.len();
    let part = |thread: bool| entries[start..end].iter().filter(|(is, _)| *is == thread).map(|(_, row)| row.clone()).collect::<Vec<_>>();
    let mut result = json!({"truncated": more, "nextCursor": more.then(|| cursor(kind, end, head))});
    if with_threads {
        result["reviewThreads"] = json!(part(true));
    }
    if with_comments {
        result["comments"] = json!(part(false));
    }
    result
}

type GuideKey = (PathBuf, String, u64);

struct GuideRun {
    head: String,
    running: bool,
    error: Option<String>,
}

/// The guide of a pull request: what was written last, and the run that writes the next one.
#[derive(Default)]
struct Guide {
    written: Option<(String, Vec<forge::Stop>)>,
    run: Option<GuideRun>,
}

fn guides() -> &'static Mutex<HashMap<GuideKey, Guide>> {
    static GUIDES: OnceLock<Mutex<HashMap<GuideKey, Guide>>> = OnceLock::new();
    GUIDES.get_or_init(Mutex::default)
}

/// Keeps what a run ended with; one of an older head never replaces the run that took its place.
pub(super) fn keep_guide(place: &Place, repo: &str, number: u64, head: &str, ended: Result<Vec<forge::Stop>, String>) {
    let mut all = guides().lock().unwrap();
    let guide = all.entry((place.root.clone(), repo.to_string(), number)).or_default();
    if guide.run.as_ref().is_some_and(|run| run.running && run.head != head) {
        return;
    }
    let error = match ended {
        Ok(stops) => {
            guide.written = Some((head.to_string(), stops));
            None
        }
        Err(error) => Some(ade_core::log::redact(&error)),
    };
    guide.run = Some(GuideRun { head: head.to_string(), running: false, error });
}

/// The worktree of the session's repository that has `branch` checked out.
fn worktree_of(cli: &Cli, dir: &std::path::Path, branch: &str) -> Result<PathBuf, String> {
    let listed = super::run::git(cli, dir, &["worktree", "list", "--porcelain"])?;
    let wanted = format!("branch refs/heads/{branch}");
    listed
        .split("\n\n")
        .find(|entry| entry.lines().any(|line| line == wanted))
        .and_then(|entry| entry.lines().find_map(|line| line.strip_prefix("worktree ")))
        .map(PathBuf::from)
        .ok_or_else(|| format!("No worktree of this repository has {branch} checked out. Nothing was pushed."))
}

fn create(app: &AppHandle, meta: &SessionMeta, desk: &Desk, input: Create) -> Result<Value, String> {
    let sessions = app.state::<Sessions>();
    let full = app_approval::full_access(&sessions, &meta.id);
    // Looked up once: a turn that ends from here on was stopped with the push still in it, and that pushes nothing.
    let can_ask = app_approval::can_ask(&sessions, &meta.id);
    let ask = |details: Value| {
        if !can_ask {
            return Reply::Unavailable;
        }
        app_approval::ask(&sessions, &meta.id, "Run this repository's push hooks?", json!({"title": "Push hooks approval", "kind": "execute", "_meta": {"ade": {"pushHooks": details}}}))
    };
    let on_push = |dir: &std::path::Path, branch: &str| super::record_push(app, &meta.id, dir, branch);
    let result = desk.create(input, full, ask, on_push)?;
    if let Some(number) = result["number"].as_u64() {
        set_link(app, &meta.id, &[number], true)?;
    }
    Ok(result)
}

impl Desk {
    /// Pushes the branch and opens its pull request, or finds the one that is open. Without full access `ask` is shown
    /// the hooks the push would run, each time they are not the ones it was shown before. When nobody can be asked, the
    /// push runs none of them and the result says so.
    fn create(&self, input: Create, full: bool, ask: impl Fn(Value) -> Reply, on_push: impl Fn(&std::path::Path, &str)) -> Result<Value, String> {
        let (cli, provider) = (self.cli(), self.reach.provider);
        if !matches!(provider, Provider::Github | Provider::Gitlab) {
            return Err(format!("Agent cannot open a pull request on {} yet. Nothing was pushed.", provider.label()));
        }
        if input.title.trim().is_empty() {
            return Err("A PR needs a title. Nothing was pushed.".into());
        }
        let dir = match &input.head {
            Some(branch) => worktree_of(cli, &self.place.dir, branch)?,
            None => self.place.dir.clone(),
        };
        if !input.base.is_empty() {
            git::branch_name(cli, &dir, &input.base)?;
        }
        let pushed = |branch: &str| on_push(&dir, branch);
        let (mut token, mut asked, mut notes) = (None::<String>, 0, Vec::new());
        let branch = loop {
            let now = git::status(cli, &dir, &self.reach.settings);
            git::ready_for_pr(&now)?;
            let Some(stopped) = git::push_for_pr(cli, &dir, &now, token.as_deref(), &pushed)? else { break now.branch };
            let Some(confirm) = stopped.confirm else { return Err(stopped.message) };
            if asked == HOOKS_ASKED_AT_MOST {
                return Err(HOOKS_CHANGING.into());
            }
            asked += 1;
            // Named after the token was made: hooks that change in between fail the token and are asked about again.
            let reply = if full { Reply::Allowed } else { ask(push_hooks::named(cli, &dir, &now.branch)?) };
            token = match reply {
                Reply::Allowed => Some(confirm.token),
                Reply::Declined => return Err(HOOKS_DECLINED.into()),
                Reply::Unanswered => return Err(HOOKS_UNANSWERED.into()),
                Reply::Unavailable => {
                    if git::push_without_hooks(cli, &dir, &now, &pushed)? {
                        notes.push(HOOKS_SKIPPED.to_string());
                    }
                    break now.branch;
                }
            };
        };
        let (number, url, created) = match self.of_branch(&branch, true)?.first() {
            Some(open) => (open["number"].as_u64().unwrap_or_default(), text(&open["url"]).to_string(), false),
            None => {
                let action = ForgeGitAction::CreatePr { title: input.title, body: input.body, draft: input.draft, base: input.base };
                let outcome = git::act_for_session(cli, &dir, &self.reach.settings, action, None, &pushed)?;
                if !outcome.done {
                    return Err("The branch changed while the PR was opened. No PR was opened. Call again.".into());
                }
                (outcome.url.rsplit('/').next().and_then(|tail| tail.parse().ok()).unwrap_or_default(), outcome.url, true)
            }
        };
        if number == 0 {
            return Err("The host accepted the PR but does not list it yet. Find it with pull_request_list.".into());
        }
        let mut result = self.identity(number, &url);
        (result["headBranch"], result["created"]) = (json!(branch), json!(created));
        let refused: Vec<String> = input.labels.iter().filter_map(|name| self.act(number, || ForgeAction::AddLabel { name: name.clone() }).err()).collect();
        if let Some(why) = refused.first() {
            notes.push(format!("It is open, but {} of its labels were not added: {why}", refused.len()));
        }
        if !notes.is_empty() {
            result["note"] = json!(notes.join(" "));
        }
        Ok(result)
    }
}

#[cfg(all(test, unix))]
use super::tests;

#[cfg(all(test, unix))]
#[path = "agent_tests.rs"]
mod agent_tests;
