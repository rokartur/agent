//! Pull requests and issues (T3-126, T3-127, T3-131) on GitHub through `gh` and on GitLab through `glab`. GitLab's
//! JSON is turned into the fields `gh` prints, so the page and the rules of `ade_core::forge` read one shape.

use std::path::Path;

use ade_core::forge;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ci::Run;
use super::confirm::{ForgeOutcome, ask};
use super::host::Provider;
use super::run::{Cli, Program, READ, WRITE};
use super::settings::ForgeSettings;
use super::{ForgeAction, ForgeKind, Reach, gitlab, history};

const PR_LIST: &str = "createdAt,number,title,author,headRefName,baseRefName,headRefOid,isDraft,state,url,labels,reviewDecision,statusCheckRollup,mergeStateStatus,mergeable,reviewRequests,additions,deletions,updatedAt,mergedAt,closedAt";
const ISSUE_LIST: &str = "id,createdAt,number,title,author,labels,updatedAt,state,url,assignees";
const PR_DETAIL: &str = "id,number,title,body,url,author,state,isDraft,headRefName,baseRefName,headRefOid,isCrossRepository,maintainerCanModify,reviewDecision,mergeStateStatus,mergeable,statusCheckRollup,reviews,comments,commits,labels,reviewRequests,assignees,files,additions,deletions,autoMergeRequest,createdAt,updatedAt,mergedAt,closedAt";
const LINKED_PR: &str =
    "number,title,author,updatedAt,state,url,isDraft,headRefName,baseRefName,headRefOid,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup,additions,deletions,changedFiles,files";
const ISSUE_DETAIL: &str = "id,number,title,body,url,author,state,stateReason,labels,assignees,comments,createdAt,updatedAt,closedAt";

/// What the list asks for. Every field is optional: empty means any.
#[derive(Clone, Debug, Default, Deserialize, specta::Type)]
#[serde(default)]
pub struct ForgeQuery {
    /// `open` (the default), `closed`, `merged` or `all`.
    pub state: String,
    /// The host's own search text.
    pub search: String,
    pub author: String,
    pub assignee: String,
    pub label: String,
    /// At most this many, 100 when 0.
    pub limit: u32,
    /// Whose review is asked for: the agent's tools set it, the page does not.
    #[serde(skip)]
    #[specta(skip)]
    pub reviewer: String,
}

/// A value the user typed, as one argument that cannot be read as an option.
pub(super) fn flag(name: &str, value: &str) -> String {
    format!("--{name}={value}")
}

pub fn list(cli: &Cli, dir: &Path, provider: Provider, kind: ForgeKind, query: &ForgeQuery) -> Result<Vec<Value>, String> {
    let state = match query.state.as_str() {
        "" | "open" => "open",
        "closed" => "closed",
        "merged" if matches!(kind, ForgeKind::PullRequests) => "merged",
        "all" => "all",
        other => return Err(format!("No state {other}: it is open, closed, merged or all.")),
    };
    let limit = if query.limit == 0 { 100 } else { query.limit.min(500) } as usize;
    let filters: Vec<String> = [("search", &query.search), ("author", &query.author), ("assignee", &query.assignee), ("label", &query.label), ("reviewer", &query.reviewer)]
        .into_iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(name, value)| flag(name, value.trim()))
        .collect();
    match provider {
        Provider::Github => {
            let (noun, fields) = match kind {
                ForgeKind::PullRequests => ("pr", PR_LIST),
                ForgeKind::Issues => ("issue", ISSUE_LIST),
            };
            let limit = limit.to_string();
            let ask = |fields: &str| {
                let mut args = vec![noun, "list", "--state", state, "--limit", &limit, "--json", fields];
                args.extend(filters.iter().map(String::as_str));
                cli.json(Program::Gh, dir, &args)
            };
            let listed = match ask(fields) {
                // GitHub refuses the whole list to a classic token without `read:org`, as a requested team names its organization.
                Err(error) if error.contains("read:org") => ask(&fields.replace("reviewRequests,", ""))?,
                listed => listed?,
            };
            Ok(listed.as_array().cloned().unwrap_or_default())
        }
        Provider::Gitlab => {
            let noun = match kind {
                ForgeKind::PullRequests => "mr",
                ForgeKind::Issues => "issue",
            };
            // GitLab answers with a hundred rows at most, whatever is asked for.
            const PAGE: usize = 100;
            let per_page = flag("per-page", &limit.min(PAGE).to_string());
            let mut asked = Vec::new();
            match state {
                "closed" => asked.push("--closed"),
                "merged" => asked.push("--merged"),
                "all" => asked.push("--all"),
                _ => {}
            }
            asked.extend(filters.iter().map(String::as_str));
            let mut rows = Vec::new();
            for page in 1..=limit.div_ceil(PAGE) {
                let page = flag("page", &page.to_string());
                let listed = cli.json(Program::Glab, dir, &[&[noun, "list", "--output=json", &per_page, &page], asked.as_slice()].concat())?;
                let listed = listed.as_array().cloned().unwrap_or_default();
                rows.extend(listed.iter().map(|item| from_gitlab(item, &Value::Null)));
                if listed.len() < PAGE {
                    break;
                }
            }
            rows.truncate(limit);
            Ok(rows)
        }
        other => Err(format!("Agent cannot list {} yet. Open the repository on the host.", other.label())),
    }
}

/// A GitLab merge request or issue with its notes, in `gh`'s field names.
pub fn from_gitlab(item: &Value, notes: &Value) -> Value {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let login = |user: &Value| json!({"login": text(&user["username"]), "name": text(&user["name"]), "avatarUrl": user["avatar_url"]});
    let state = match item["state"].as_str().unwrap_or("") {
        "opened" => "OPEN",
        "merged" => "MERGED",
        "closed" => "CLOSED",
        other => other,
    };
    let merge = match item["detailed_merge_status"].as_str().unwrap_or("") {
        "mergeable" => "CLEAN",
        "conflict" | "broken_status" => "DIRTY",
        "need_rebase" => "BEHIND",
        "draft_status" => "DRAFT",
        "" | "checking" | "unchecked" | "preparing" => "UNKNOWN",
        _ => "BLOCKED",
    };
    let review = match item["detailed_merge_status"].as_str().unwrap_or("") {
        "not_approved" => "REVIEW_REQUIRED",
        "requested_changes" => "CHANGES_REQUESTED",
        _ => "",
    };
    let pipeline = &item["head_pipeline"];
    let checks = if pipeline.is_object() {
        let outcome = match pipeline["status"].as_str().unwrap_or("") {
            "success" | "skipped" | "manual" => "SUCCESS",
            "failed" | "canceled" => "FAILURE",
            _ => "PENDING",
        };
        json!([{"name": "pipeline", "state": outcome, "targetUrl": text(&pipeline["web_url"])}])
    } else {
        json!([])
    };
    let comments: Vec<Value> = notes
        .as_array()
        .into_iter()
        .flatten()
        .filter(|note| note["system"] != true)
        .map(|note| json!({"id": note["id"].to_string(), "author": login(&note["author"]), "body": text(&note["body"]), "createdAt": text(&note["created_at"])}))
        .collect();
    json!({
        "number": item["iid"], "title": text(&item["title"]), "body": text(&item["description"]), "url": text(&item["web_url"]),
        "author": login(&item["author"]), "state": state, "isDraft": item["draft"] == true || item["work_in_progress"] == true,
        "headRefName": text(&item["source_branch"]), "baseRefName": text(&item["target_branch"]), "headRefOid": text(&item["sha"]),
        "mergeStateStatus": merge, "reviewDecision": review, "statusCheckRollup": checks,
        "labels": item["labels"].as_array().into_iter().flatten().map(|label| json!({"name": label.as_str().unwrap_or("")})).collect::<Vec<_>>(),
        "reviewRequests": item["reviewers"].as_array().into_iter().flatten().map(login).collect::<Vec<_>>(),
        "assignees": item["assignees"].as_array().into_iter().flatten().map(login).collect::<Vec<_>>(),
        "comments": comments, "commentCount": item["user_notes_count"], "reviews": [], "commits": [], "mergeable": if merge == "DIRTY" { "CONFLICTING" } else { "UNKNOWN" },
        "createdAt": text(&item["created_at"]), "updatedAt": text(&item["updated_at"]), "mergedAt": text(&item["merged_at"]), "closedAt": text(&item["closed_at"]),
        "autoMergeRequest": if item["merge_when_pipeline_succeeds"] == true { json!({}) } else { Value::Null },
        "isCrossRepository": item["source_project_id"] != item["target_project_id"], "maintainerCanModify": item["allow_collaboration"] == true,
    })
}

/// What `gh pr view` leaves out: the review threads, the files marked viewed, the merge queue, and what the viewer may
/// do with each comment.
const PR_MORE: &str = "query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$number){isInMergeQueue comments(last:100){nodes{id author{__typename} viewerCanUpdate reactionGroups{content viewerHasReacted users{totalCount}}}} reviewThreads(first:100){nodes{id isResolved path line comments(first:50){nodes{id author{login __typename} body createdAt viewerCanUpdate reactionGroups{content viewerHasReacted users{totalCount}}}}}} files(first:100){nodes{path viewerViewedState}}}}}";
const ISSUE_MORE: &str = "query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){issue(number:$number){comments(last:100){nodes{id author{__typename} viewerCanUpdate reactionGroups{content viewerHasReacted users{totalCount}}}} closedByPullRequestsReferences(first:20,includeClosedPrs:true){nodes{number title url state isDraft repository{nameWithOwner}}} timelineItems(last:100,itemTypes:[CLOSED_EVENT,REOPENED_EVENT,LABELED_EVENT,UNLABELED_EVENT,ASSIGNED_EVENT,UNASSIGNED_EVENT,RENAMED_TITLE_EVENT,CROSS_REFERENCED_EVENT]){nodes{__typename ...on ClosedEvent{id createdAt stateReason actor{__typename login}} ...on ReopenedEvent{id createdAt actor{__typename login}} ...on LabeledEvent{id createdAt actor{__typename login} label{name}} ...on UnlabeledEvent{id createdAt actor{__typename login} label{name}} ...on AssignedEvent{id createdAt actor{__typename login} assignee{...on User{login} ...on Bot{login}}} ...on UnassignedEvent{id createdAt actor{__typename login} assignee{...on User{login} ...on Bot{login}}} ...on RenamedTitleEvent{id createdAt actor{__typename login} currentTitle} ...on CrossReferencedEvent{id createdAt actor{__typename login} source{__typename ...on PullRequest{number title url state isDraft repository{nameWithOwner}} ...on Issue{number title url state repository{nameWithOwner}}}}}}}}}";
const QUEUED: &str = "query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$number){id isInMergeQueue}}}";

/// `query` about item `number` of the checkout's repository; null when the host did not answer it.
fn more_of(cli: &Cli, dir: &Path, number: u64, query: &str) -> Value {
    cli.json(Program::Gh, dir, &["api", "graphql", "-F", "owner={owner}", "-F", "repo={repo}", "-F", &format!("number={number}"), "-f", &format!("query={query}")]).unwrap_or_default()["data"]["repository"]
        .take()
}

/// Whether an app wrote a comment, so the page can leave it out.
fn is_bot(comment: &Value) -> Value {
    (comment["author"]["__typename"] == "Bot").into()
}

/// Adds to each comment `gh` listed what the viewer may do with it and which reactions are the viewer's.
fn add_viewer(item: &mut Value, more: &Value) {
    let known: Vec<&Value> = more["nodes"].as_array().into_iter().flatten().collect();
    for comment in item["comments"].as_array_mut().into_iter().flatten() {
        if let Some(found) = known.iter().find(|each| each["id"].is_string() && each["id"] == comment["id"]) {
            for field in ["viewerCanUpdate", "reactionGroups"] {
                comment[field] = found[field].clone();
            }
            comment["isBot"] = is_bot(found);
        }
    }
}

/// One pull request or issue with everything the page shows, and its unified diff.
pub fn read(cli: &Cli, dir: &Path, provider: Provider, kind: ForgeKind, number: u64) -> Result<(Value, String), String> {
    let n = number.to_string();
    match (provider, kind) {
        (Provider::Github, ForgeKind::PullRequests) => {
            let mut pr = cli.json(Program::Gh, dir, &["pr", "view", &n, "--json", PR_DETAIL])?;
            let more = &more_of(cli, dir, number, PR_MORE)["pullRequest"];
            add_viewer(&mut pr, &more["comments"]);
            pr["isInMergeQueue"] = more["isInMergeQueue"].clone();
            pr["threads"] = more["reviewThreads"]["nodes"].clone();
            for thread in pr["threads"].as_array_mut().into_iter().flatten() {
                for comment in thread["comments"]["nodes"].as_array_mut().into_iter().flatten() {
                    comment["isBot"] = is_bot(comment);
                }
            }
            pr["viewed"] = more["files"]["nodes"].as_array().into_iter().flatten().filter(|file| file["viewerViewedState"] == "VIEWED").map(|file| file["path"].clone()).collect();
            pr["changedSinceViewed"] = more["files"]["nodes"].as_array().into_iter().flatten().filter(|file| file["viewerViewedState"] == "DISMISSED").map(|file| file["path"].clone()).collect();
            let patch = cli.text(Program::Gh, dir, &["pr", "diff", &n], READ).unwrap_or_default();
            Ok((pr, patch))
        }
        (Provider::Github, ForgeKind::Issues) => {
            let mut issue = cli.json(Program::Gh, dir, &["issue", "view", &n, "--json", ISSUE_DETAIL])?;
            let more = &more_of(cli, dir, number, ISSUE_MORE)["issue"];
            add_viewer(&mut issue, &more["comments"]);
            history::add_history(&mut issue, more);
            Ok((issue, String::new()))
        }
        (Provider::Gitlab, kind) => {
            let noun = if matches!(kind, ForgeKind::PullRequests) { "merge_requests" } else { "issues" };
            let item = cli.json(Program::Glab, dir, &["api", &format!("projects/:id/{noun}/{number}")])?;
            let notes = history::gitlab_notes(cli, dir, &format!("projects/:id/{noun}/{number}"));
            let mut read = from_gitlab(&item, &notes);
            let patch = if matches!(kind, ForgeKind::PullRequests) { cli.text(Program::Glab, dir, &["mr", "diff", &n], READ).unwrap_or_default() } else { String::new() };
            read["files"] = patch_files(&patch);
            if matches!(kind, ForgeKind::PullRequests) {
                read["statusCheckRollup"] = json!(gitlab::jobs(cli, dir, &item));
            }
            gitlab::converse(cli, dir, kind, number, &item, &mut read);
            Ok((read, patch))
        }
        (other, _) => Err(format!("Agent cannot read {} yet. Open it on the host.", other.label())),
    }
}

/// What a link shows of its pull request or issue: title, state, page and checks.
pub fn list_one(cli: &Cli, dir: &Path, provider: Provider, kind: ForgeKind, number: u64) -> Result<Value, String> {
    let n = number.to_string();
    match (provider, kind) {
        (Provider::Github, ForgeKind::PullRequests) => cli.json(Program::Gh, dir, &["pr", "view", &n, "--json", "number,title,state,url,statusCheckRollup"]),
        (Provider::Github, ForgeKind::Issues) => cli.json(Program::Gh, dir, &["issue", "view", &n, "--json", "number,title,state,url"]),
        (Provider::Gitlab, kind) => {
            let noun = if matches!(kind, ForgeKind::PullRequests) { "merge_requests" } else { "issues" };
            Ok(from_gitlab(&cli.json(Program::Glab, dir, &["api", &format!("projects/:id/{noun}/{number}")])?, &Value::Null))
        }
        (other, _) => Err(format!("Agent cannot read {} yet.", other.label())),
    }
}

/// What the thread details card shows of a link: `list_one` with the branches, the size and whether it can merge.
pub fn link_item(cli: &Cli, dir: &Path, provider: Provider, kind: ForgeKind, number: u64) -> Result<Value, String> {
    if provider != Provider::Github {
        return list_one(cli, dir, provider, kind, number);
    }
    let n = number.to_string();
    match kind {
        ForgeKind::PullRequests => cli.json(Program::Gh, dir, &["pr", "view", &n, "--json", LINKED_PR]),
        ForgeKind::Issues => cli.json(Program::Gh, dir, &["issue", "view", &n, "--json", "number,title,author,updatedAt,state,url,assignees,comments"]),
    }
}

/// The files of a unified diff with their added and removed lines, as `gh` lists a pull request's files.
pub fn patch_files(patch: &str) -> Value {
    let mut files: Vec<(String, u64, u64)> = Vec::new();
    for line in patch.lines() {
        if let Some(names) = line.strip_prefix("diff --git ") {
            let path = names.rsplit_once(" b/").map_or(names, |(_, path)| path);
            files.push((path.to_string(), 0, 0));
        } else if let Some(file) = files.last_mut() {
            if line.starts_with('+') && !line.starts_with("+++") {
                file.1 += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                file.2 += 1;
            }
        }
    }
    files.into_iter().map(|(path, additions, deletions)| json!({"path": path, "additions": additions, "deletions": deletions})).collect()
}

/// A line of a unified diff: its file's name on each side, its number on each side and whether it was added (`+`),
/// removed (`-`) or is context (` `). An added line's `old` is the old line that follows it, a removed line's `new` the
/// new one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spot {
    pub old_path: String,
    pub new_path: String,
    pub old: u32,
    pub new: u32,
    pub kind: char,
}

/// `text` as part of a URL, keeping letters, digits and the bytes of `keep`.
pub(super) fn encoded(text: &str, keep: &[u8]) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() || keep.contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

/// Whether a listed item is one the query asks for, on a host that cannot narrow the list itself.
pub(super) fn matches(item: &Value, query: &ForgeQuery) -> bool {
    let is = |value: &Value, wanted: &str| value.as_str().is_some_and(|value| value.eq_ignore_ascii_case(wanted));
    let any = |field: &str, key: &str, wanted: &str| wanted.is_empty() || item[field].as_array().into_iter().flatten().any(|each| is(&each[key], wanted));
    let search = query.search.trim().to_lowercase();
    let found = search.is_empty()
        || search.trim_start_matches('#').parse::<u64>().is_ok_and(|number| item["number"] == number)
        || ["title", "body", "headRefName"].iter().any(|field| item[*field].as_str().is_some_and(|text| text.to_lowercase().contains(&search)));
    let author = query.author.trim();
    found
        && (author.is_empty() || is(&item["author"]["login"], author))
        && any("labels", "name", query.label.trim())
        && any("assignees", "login", query.assignee.trim())
        && any("reviewRequests", "login", query.reviewer.trim())
}

/// Where line `line` of `path` is in `patch`, by its number on the old or the new side.
pub(super) fn spot(patch: &str, path: &str, line: u32, old_side: bool) -> Option<Spot> {
    let named = |text: &str, side: &str| text.strip_prefix(side).unwrap_or(text).trim_end_matches('\t').to_string();
    let (mut old_path, mut new_path) = (String::new(), String::new());
    let (mut old, mut new, mut old_left, mut new_left) = (0u32, 0u32, 0u32, 0u32);
    for text in patch.lines() {
        if old_left == 0 && new_left == 0 {
            if text.starts_with("diff --git ") {
                (old_path, new_path) = (String::new(), String::new());
            } else if let Some(name) = text.strip_prefix("--- ") {
                old_path = named(name, "a/");
            } else if let Some(name) = text.strip_prefix("+++ ") {
                new_path = named(name, "b/");
            } else if let Some(hunk) = text.strip_prefix("@@ -") {
                let range = |text: &str| {
                    let (start, count) = text.split_once(',').unwrap_or((text, "1"));
                    Some((start.parse::<u32>().ok()?, count.parse::<u32>().ok()?))
                };
                let (before, after) = hunk.split_once(" @@")?.0.split_once(" +")?;
                ((old, old_left), (new, new_left)) = (range(before)?, range(after)?);
            }
            continue;
        }
        let kind = text.chars().next().unwrap_or(' ');
        if kind == '\\' {
            continue;
        }
        let here = if old_side { kind != '+' && old == line } else { kind != '-' && new == line };
        if here && (path == new_path || path == old_path) {
            // A file that was added or deleted has a name on one side only.
            let of = |name: &str, other: &str| if name == "/dev/null" { other.to_string() } else { name.to_string() };
            return Some(Spot { old_path: of(&old_path, &new_path), new_path: of(&new_path, &old_path), old, new, kind });
        }
        if kind != '+' {
            (old, old_left) = (old + 1, old_left.saturating_sub(1));
        }
        if kind != '-' {
            (new, new_left) = (new + 1, new_left.saturating_sub(1));
        }
    }
    None
}

/// One entry of the timeline: a commit, a comment or a review, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ForgeEvent {
    /// When, as the host wrote it (ISO 8601); they sort as text.
    pub at: String,
    /// `opened`, `commit`, `comment`, `review`, `merged` or `closed`.
    pub kind: String,
    pub author: String,
    pub text: String,
    /// A comment's id, for a reaction, or a commit's.
    pub id: String,
    /// A review's verdict: `APPROVED`, `CHANGES_REQUESTED`, `COMMENTED`.
    pub state: String,
}

pub fn timeline(item: &Value) -> Vec<ForgeEvent> {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let event = |at: &Value, kind: &str, author: &Value, body: &Value| ForgeEvent {
        at: text(at),
        kind: kind.to_string(),
        author: text(&author["login"]),
        text: text(body),
        id: String::new(),
        state: String::new(),
    };
    let mut events = vec![event(&item["createdAt"], "opened", &item["author"], &Value::Null)];
    for commit in item["commits"].as_array().into_iter().flatten() {
        events.push(ForgeEvent { id: text(&commit["oid"]), ..event(&commit["committedDate"], "commit", &commit["authors"][0], &commit["messageHeadline"]) });
    }
    for comment in item["comments"].as_array().into_iter().flatten() {
        events.push(ForgeEvent { id: text(&comment["id"]), ..event(&comment["createdAt"], "comment", &comment["author"], &comment["body"]) });
    }
    for review in item["reviews"].as_array().into_iter().flatten() {
        events.push(ForgeEvent { state: text(&review["state"]), ..event(&review["submittedAt"], "review", &review["author"], &review["body"]) });
    }
    for (field, kind) in [("mergedAt", "merged"), ("closedAt", "closed")] {
        if item[field].as_str().is_some_and(|at| !at.is_empty()) && !(kind == "closed" && item["state"] == "MERGED") {
            events.push(event(&item[field], kind, &Value::Null, &Value::Null));
        }
    }
    events.retain(|event| !event.at.is_empty() || event.kind == "opened");
    events.sort_by(|a, b| a.at.cmp(&b.at));
    events
}

/// A comment on a line of the diff, kept on the page until the review is sent.
#[derive(Clone, Debug, PartialEq, Deserialize, specta::Type)]
pub struct ForgeLineComment {
    pub path: String,
    pub line: u32,
    /// The first line of a comment on several.
    #[serde(default)]
    pub start_line: Option<u32>,
    /// `old` for a removed line; anything else is the new side.
    #[serde(default)]
    pub side: String,
    pub body: String,
}

fn graphql(cli: &Cli, dir: &Path, query: &str, variables: &[(&str, &str)]) -> Result<Value, String> {
    let query = format!("query={query}");
    let fields: Vec<String> = variables.iter().map(|(name, value)| format!("{name}={value}")).collect();
    let mut args = vec!["api", "graphql", "-f", &query];
    for field in &fields {
        args.extend(["-f", field]);
    }
    let reply: Value = serde_json::from_str(&cli.text(Program::Gh, dir, &args, WRITE)?).unwrap_or_default();
    match reply["errors"][0]["message"].as_str() {
        Some(error) => Err(format!("GitHub refused it: {error}")),
        None => Ok(reply),
    }
}

/// Each reaction as the page names it, as GitHub's GraphQL does and as GitLab's award is called.
pub(super) const REACTIONS: [(&str, &str, &str); 8] = [
    ("+1", "THUMBS_UP", "thumbsup"),
    ("-1", "THUMBS_DOWN", "thumbsdown"),
    ("laugh", "LAUGH", "laughing"),
    ("hooray", "HOORAY", "tada"),
    ("confused", "CONFUSED", "confused"),
    ("heart", "HEART", "heart"),
    ("rocket", "ROCKET", "rocket"),
    ("eyes", "EYES", "eyes"),
];

pub(super) fn reaction(content: &str) -> Result<(&'static str, &'static str, &'static str), String> {
    let content = if content.is_empty() { "+1" } else { content };
    REACTIONS.into_iter().find(|(name, ..)| *name == content).ok_or_else(|| format!("No reaction {content}."))
}

/// Reactions as (GitHub's name, login) pairs in `gh`'s shape, with the viewer's own marked.
pub(super) fn reaction_groups(given: &[(&str, &str)], me: &str) -> Value {
    REACTIONS
        .into_iter()
        .filter_map(|(_, content, _)| {
            let logins: Vec<&str> = given.iter().filter(|(name, _)| *name == content).map(|(_, login)| *login).collect();
            let mine = !me.is_empty() && logins.iter().any(|login| login.eq_ignore_ascii_case(me));
            (!logins.is_empty()).then(|| json!({"content": content, "users": {"totalCount": logins.len()}, "viewerHasReacted": mine}))
        })
        .collect()
}

/// The head a merge or a review is for. When the page read an older one, new commits were pushed since: the action
/// is refused until the page loads them.
pub(super) fn same_head(cli: &Cli, dir: &Path, provider: Provider, number: u64, seen: &str, what: &str) -> Result<Value, String> {
    let now = match provider {
        Provider::Gitlab => from_gitlab(&cli.json(Program::Glab, dir, &["api", &format!("projects/:id/merge_requests/{number}")])?, &Value::Null),
        _ => cli.json(Program::Gh, dir, &["pr", "view", &number.to_string(), "--json", "number,title,headRefOid,headRefName,baseRefName,state,isCrossRepository,commits,body"])?,
    };
    unmoved(now, number, seen, what)
}

/// Whether both name one commit. Bitbucket shortens a commit to 12 characters, and an agent may name one by the whole
/// hash that Git gave it, or by the start of it.
pub(super) fn same_commit(one: &str, other: &str) -> bool {
    let (short, long) = if one.len() < other.len() { (one, other) } else { (other, one) };
    let hash = |text: &str| text.bytes().all(|byte| byte.is_ascii_hexdigit());
    one == other || (short.len() >= 7 && hash(short) && hash(long) && long[..short.len()].eq_ignore_ascii_case(short))
}

/// `now` when its head is still the one the page read (`seen`), or when the page named none.
pub(super) fn unmoved(now: Value, number: u64, seen: &str, what: &str) -> Result<Value, String> {
    let head = now["headRefOid"].as_str().unwrap_or("");
    if !seen.is_empty() && !head.is_empty() && !same_commit(head, seen) {
        return Err(format!("New commits were pushed to #{number} since you loaded it. Click \"Load new commits\", look at them, then {what} again. Nothing was changed."));
    }
    Ok(now)
}

/// The question before a merge of what `now` shows, or `None` once it was answered with yes.
pub(super) fn ask_merge(confirm: Option<&str>, dir: &Path, number: u64, (method, auto): (&str, bool), now: &Value) -> Option<ForgeOutcome> {
    let text = |field: &str, none: &str| now[field].as_str().unwrap_or(none).to_string();
    let how = match (method, auto) {
        (_, true) => "once its requirements pass",
        ("squash", _) => "as one squashed commit",
        ("rebase", _) => "by rebasing its commits",
        _ => "with a merge commit",
    };
    let detail = format!("This merges {} into {} {how}. It cannot be undone from Agent.", text("headRefName", "the branch"), text("baseRefName", "its base"));
    ask(confirm, &["merge", &dir.to_string_lossy(), &number.to_string(), method, if auto { "auto" } else { "" }, &text("headRefOid", "")], format!("Merge #{number}?"), detail)
}

/// The question before a pull request is closed; `after` says whether it opens again.
pub(super) fn ask_close(confirm: Option<&str>, dir: &Path, number: u64, after: &str) -> Option<ForgeOutcome> {
    ask(confirm, &["close", &dir.to_string_lossy(), "pr", &number.to_string()], format!("Close #{number}?"), format!("This closes the pull request without merging. {after}"))
}

pub(super) fn merged(number: u64, auto: bool) -> ForgeOutcome {
    ForgeOutcome::done(if auto { format!("#{number} merges once its requirements pass.") } else { format!("Merged #{number}.") })
}

/// The branch `DeleteBranch` may delete: of a pull request that is no longer open, in the repository itself.
pub(super) fn deletable(number: u64, now: &Value) -> Result<String, String> {
    let branch = now["headRefName"].as_str().unwrap_or("").to_string();
    if now["state"] == "OPEN" {
        return Err(format!("#{number} is still open. Merge or close it before deleting {branch}."));
    }
    if now["isCrossRepository"] == true || branch.is_empty() {
        return Err("The branch is in a fork, which only its owner can delete.".to_string());
    }
    Ok(branch)
}

pub(super) fn ask_delete(confirm: Option<&str>, dir: &Path, number: u64, branch: &str) -> Option<ForgeOutcome> {
    ask(
        confirm,
        &["delete-branch", &dir.to_string_lossy(), &number.to_string(), branch],
        format!("Delete the branch {branch}?"),
        format!("This deletes {branch} on the host. Your local branch stays. Commits that are in no other branch can be lost."),
    )
}

/// What the page is told of a review that stopped halfway: its draft holds only what is not posted.
pub(super) const REST_KEPT: &str = " The rest is kept here; send it again.";

/// What a host that takes a review's parts one at a time answered. When it refused one after others went out, the
/// outcome says how many are there, so none is sent twice.
pub(super) fn review_sent(posted: u32, parts: u32, failure: Option<String>) -> Result<ForgeOutcome, String> {
    match failure {
        None => Ok(ForgeOutcome::done("Sent the review.")),
        Some(error) if posted == 0 => Err(format!("{error}\nYour draft comments are kept.")),
        Some(error) => Ok(ForgeOutcome { posted, message: format!("{error}\n{posted} of {parts} parts of the review were posted.{REST_KEPT}"), ..ForgeOutcome::default() }),
    }
}

/// Refuses what an issue has not, and what the host does not do, before anything is asked of the host.
pub(super) fn offered(provider: Provider, kind: ForgeKind, action: &ForgeAction) -> Result<(), String> {
    let pull_only = match action {
        ForgeAction::Merge { .. } => "merge",
        ForgeAction::DisableAutoMerge => "merge queue",
        ForgeAction::UpdateBranch | ForgeAction::DeleteBranch => "branch",
        ForgeAction::Review { .. } => "review",
        ForgeAction::SetBase { .. } => "base branch",
        ForgeAction::AddReviewer { .. } | ForgeAction::RemoveReviewer { .. } => "reviewers",
        ForgeAction::Resolve { .. } | ForgeAction::Unresolve { .. } | ForgeAction::Reply { .. } => "review threads",
        ForgeAction::Viewed { .. } => "files",
        ForgeAction::Draft | ForgeAction::Ready => "draft state",
        ForgeAction::MaintainerEdits { .. } => "maintainer edits",
        ForgeAction::Revert => "revert",
        ForgeAction::ApproveWorkflows => "workflows",
        _ => "",
    };
    let can = provider.can_on(kind);
    if matches!(kind, ForgeKind::Issues) {
        if !pull_only.is_empty() {
            return Err(format!("An issue has no {pull_only}."));
        }
        if !can.contains(&"issues") {
            return Err(format!("Agent cannot change an issue on {} yet. Do it on the host.", provider.label()));
        }
    }
    let (needs, what) = match action {
        ForgeAction::Merge { auto: true, .. } | ForgeAction::DisableAutoMerge => ("auto_merge", "merge on its own once the requirements pass"),
        ForgeAction::Merge { method, .. } => match method.as_str() {
            "squash" => ("squash", "squash and merge"),
            "merge" => ("merge_commit", "merge with a merge commit"),
            "rebase" => ("rebase", "rebase and merge"),
            other => return Err(format!("No merge method {other}")),
        },
        ForgeAction::UpdateBranch => ("update_branch", "update the branch"),
        ForgeAction::Comment { .. } => ("comment", "write a comment"),
        ForgeAction::EditComment { .. } => ("edit_comment", "edit a comment"),
        ForgeAction::Review { comments, .. } if !comments.is_empty() => ("line_comments", "send line comments"),
        ForgeAction::Review { .. } => ("review", "send a review"),
        ForgeAction::Rename { .. } | ForgeAction::SetBody { .. } => ("edit", "change the title or description"),
        ForgeAction::SetBase { .. } => ("base", "change the base branch"),
        ForgeAction::AddReviewer { .. } | ForgeAction::RemoveReviewer { .. } => ("reviewers", "change the reviewers"),
        ForgeAction::AddLabel { .. } | ForgeAction::RemoveLabel { .. } => ("labels", "change the labels"),
        ForgeAction::React { .. } => ("reactions", "change a reaction"),
        ForgeAction::Resolve { .. } | ForgeAction::Unresolve { .. } => ("resolve", "resolve a thread"),
        ForgeAction::Reply { .. } => ("reply", "reply in a thread"),
        ForgeAction::Viewed { .. } => ("viewed", "mark a file viewed"),
        ForgeAction::Close { .. } => ("close", "close it"),
        ForgeAction::Reopen => ("reopen", "reopen it"),
        ForgeAction::Draft | ForgeAction::Ready => ("draft", "change the draft state"),
        ForgeAction::MaintainerEdits { .. } => ("maintainer_edits", "change maintainer edits"),
        ForgeAction::DeleteBranch => ("delete_branch", "delete the branch"),
        ForgeAction::Revert => ("revert", "open a revert"),
        ForgeAction::ApproveWorkflows => ("approve_workflows", "approve fork workflows"),
        ForgeAction::AddAssignee { .. } | ForgeAction::RemoveAssignee { .. } => ("assignees", "change the assignees"),
        ForgeAction::SetState { .. } => ("states", "move it to a named state"),
    };
    if can.contains(&needs) {
        return match action {
            ForgeAction::Comment { body } | ForgeAction::EditComment { body, .. } | ForgeAction::Reply { body, .. } if body.trim().is_empty() => Err("Write the comment first.".to_string()),
            ForgeAction::Rename { title } if title.trim().is_empty() => Err("A title is needed.".to_string()),
            ForgeAction::Review { verdict, .. } if !["approve", "request-changes", "comment"].contains(&verdict.as_str()) => Err(format!("No review verdict {verdict}")),
            ForgeAction::SetBase { base } if base.trim().is_empty() || base.starts_with('-') => Err(format!("\"{base}\" is not a branch.")),
            ForgeAction::AddReviewer { login } | ForgeAction::RemoveReviewer { login } | ForgeAction::AddAssignee { login } | ForgeAction::RemoveAssignee { login }
                if login.trim().is_empty() || login.starts_with('-') =>
            {
                Err(format!("\"{login}\" is not a login."))
            }
            _ => Ok(()),
        };
    }
    if provider == Provider::Bitbucket && needs == "reopen" {
        return Err("Bitbucket does not reopen a declined pull request. Open a new one from the same branch.".to_string());
    }
    Err(format!("Agent cannot {what} on {}. Do it on the host.", provider.label()))
}

/// The body GitHub would give a squash commit, from the pull request's commits, when it holds an agent's credit.
/// `None` when nothing would be removed: the repository's own default then stands.
pub fn squash_body_without_credits(pr: &Value) -> Option<String> {
    let commits = pr["commits"].as_array()?;
    let body = match commits.as_slice() {
        [only] => only["messageBody"].as_str().unwrap_or("").to_string(),
        many => many
            .iter()
            .map(|commit| format!("* {}\n\n{}", commit["messageHeadline"].as_str().unwrap_or(""), commit["messageBody"].as_str().unwrap_or("")).trim().to_string())
            .collect::<Vec<_>>()
            .join("\n\n"),
    };
    let cleaned = super::git::remove_agent_credits(&body);
    (cleaned != body).then_some(cleaned)
}

/// The checkout an action runs in and the host behind it: the program that talks to the host, the folder, the kind of
/// host and the settings in force.
pub struct Site<'a> {
    pub cli: &'a Cli,
    pub dir: &'a Path,
    pub provider: Provider,
    pub settings: &'a ForgeSettings,
}

/// Does `action` on pull request or issue `number`. An action that merges, closes, deletes or reverts asks first.
pub fn act(site: Site<'_>, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let Site { cli, dir, provider, settings } = site;
    let n = number.to_string();
    let place = dir.to_string_lossy();
    let pr = matches!(kind, ForgeKind::PullRequests);
    offered(provider, kind, &action)?;
    if provider == Provider::Gitlab {
        return gitlab::act(cli, dir, kind, number, action, confirm);
    }
    let (noun, term) = if pr { ("pr", "pull request") } else { ("issue", "issue") };
    let run = |args: &[&str]| cli.text(Program::Gh, dir, args, WRITE);
    let done = |message: String| Ok(ForgeOutcome::done(message));
    match action {
        ForgeAction::Merge { method, auto, head } => {
            let now = same_head(cli, dir, provider, number, &head, "merge")?;
            let seen = now["headRefOid"].as_str().unwrap_or("").to_string();
            if let Some(asked) = ask_merge(confirm, dir, number, (&method, auto), &now) {
                return Ok(asked);
            }
            let (method_flag, matched) = (format!("--{method}"), flag("match-head-commit", &seen));
            let body = if settings.remove_agent_credits && method == "squash" { squash_body_without_credits(&now).map(|body| flag("body", &body)) } else { None };
            let mut args = vec!["pr", "merge", &n, &method_flag];
            if auto {
                args.push("--auto");
            }
            if !seen.is_empty() {
                args.push(&matched);
            }
            if let Some(body) = &body {
                args.push(body);
            }
            run(&args)?;
            Ok(merged(number, auto))
        }
        ForgeAction::DisableAutoMerge => {
            // `gh` turns auto-merge off, but leaves a pull request that is already in the queue there.
            let queued = &more_of(cli, dir, number, QUEUED)["pullRequest"];
            if queued["isInMergeQueue"] == true {
                let id = queued["id"].as_str().unwrap_or("");
                graphql(cli, dir, "mutation($id:ID!){dequeuePullRequest(input:{id:$id}){mergeQueueEntry{id}}}", &[("id", id)])?;
                return done(format!("#{number} left the merge queue."));
            }
            run(&["pr", "merge", &n, "--disable-auto"])?;
            done(format!("#{number} no longer merges on its own."))
        }
        ForgeAction::UpdateBranch => {
            run(&["pr", "update-branch", &n])?;
            done(format!("Updated the branch of #{number}."))
        }
        ForgeAction::Comment { body } => {
            run(&[noun, "comment", &n, &flag("body", &body)])?;
            done("Commented.".to_string())
        }
        ForgeAction::EditComment { comment, body, inline } => {
            let edit = if inline {
                "mutation($id:ID!,$body:String!){updatePullRequestReviewComment(input:{pullRequestReviewCommentId:$id,body:$body}){pullRequestReviewComment{id}}}"
            } else {
                "mutation($id:ID!,$body:String!){updateIssueComment(input:{id:$id,body:$body}){issueComment{id}}}"
            };
            graphql(cli, dir, edit, &[("id", &comment), ("body", &body)])?;
            done("Saved the comment.".to_string())
        }
        ForgeAction::Review { verdict, body, comments, head } => {
            if comments.is_empty() && head.is_empty() {
                run(&["pr", "review", &n, &format!("--{verdict}"), &flag("body", &body)])?;
                return done("Sent the review.".to_string());
            }
            let now = same_head(cli, dir, provider, number, &head, "send the review")?;
            if verdict != "approve" && body.trim().is_empty() && comments.is_empty() {
                return Err("Write the review's text first.".to_string());
            }
            let event = match verdict.as_str() {
                "approve" => "APPROVE",
                "request-changes" => "REQUEST_CHANGES",
                _ => "COMMENT",
            };
            let drafts: Vec<Value> = comments
                .iter()
                .map(|comment| {
                    let side = if comment.side == "old" { "LEFT" } else { "RIGHT" };
                    let mut draft = json!({"path": comment.path, "line": comment.line, "side": side, "body": comment.body});
                    if let Some(start) = comment.start_line {
                        (draft["start_line"], draft["start_side"]) = (json!(start), json!(side));
                    }
                    draft
                })
                .collect();
            let review = json!({"event": event, "body": body, "commit_id": now["headRefOid"], "comments": drafts}).to_string();
            let endpoint = format!("repos/{{owner}}/{{repo}}/pulls/{number}/reviews");
            let output = cli.run(Program::Gh, dir, &["api", "--method=POST", &endpoint, "--input=-"], Some(review.as_bytes()), WRITE)?;
            if !output.status.success() {
                return Err(format!("{}\nYour draft comments are kept.", cli.failed(Program::Gh, &["api", "reviews"], &output)));
            }
            done(match comments.len() {
                0 => "Sent the review.".to_string(),
                many => format!("Sent the review with {many} line comment{}.", if many == 1 { "" } else { "s" }),
            })
        }
        ForgeAction::Rename { title } => {
            run(&[noun, "edit", &n, &flag("title", &title)])?;
            done("Renamed.".to_string())
        }
        ForgeAction::SetBody { body } => {
            run(&[noun, "edit", &n, &flag("body", &body)])?;
            done("Saved the description.".to_string())
        }
        ForgeAction::SetBase { base } => {
            run(&[noun, "edit", &n, &flag("base", base.trim())])?;
            done(format!("#{number} now merges into {}.", base.trim()))
        }
        ForgeAction::AddReviewer { login } => {
            run(&[noun, "edit", &n, &flag("add-reviewer", &login)])?;
            done(format!("Asked {login} for a review."))
        }
        ForgeAction::RemoveReviewer { login } => {
            run(&[noun, "edit", &n, &flag("remove-reviewer", &login)])?;
            done(format!("{login} is no longer asked for a review."))
        }
        ForgeAction::AddLabel { name } => {
            run(&[noun, "edit", &n, &flag("add-label", &name)])?;
            done(format!("Added the label {name}."))
        }
        ForgeAction::RemoveLabel { name } => {
            run(&[noun, "edit", &n, &flag("remove-label", &name)])?;
            done(format!("Removed the label {name}."))
        }
        ForgeAction::AddAssignee { login } => {
            run(&[noun, "edit", &n, &flag("add-assignee", login.trim())])?;
            done(format!("Assigned {login}."))
        }
        ForgeAction::RemoveAssignee { login } => {
            run(&[noun, "edit", &n, &flag("remove-assignee", login.trim())])?;
            done(format!("{login} is no longer assigned."))
        }
        ForgeAction::SetState { .. } => Err("Close or reopen it: only Azure Boards has named states.".to_string()),
        ForgeAction::React { comment, content, remove } => {
            let (_, content, _) = reaction(&content)?;
            let edit = if remove { "removeReaction" } else { "addReaction" };
            graphql(cli, dir, &format!("mutation($id:ID!){{{edit}(input:{{subjectId:$id,content:{content}}}){{reaction{{content}}}}}}"), &[("id", &comment)])?;
            done(if remove { "Removed the reaction." } else { "Reacted." }.to_string())
        }
        ForgeAction::Resolve { thread } => {
            graphql(cli, dir, "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{isResolved}}}", &[("id", &thread)])?;
            done("Resolved the thread.".to_string())
        }
        ForgeAction::Unresolve { thread } => {
            graphql(cli, dir, "mutation($id:ID!){unresolveReviewThread(input:{threadId:$id}){thread{isResolved}}}", &[("id", &thread)])?;
            done("Reopened the thread.".to_string())
        }
        ForgeAction::Reply { thread, body } => {
            graphql(cli, dir, "mutation($id:ID!,$body:String!){addPullRequestReviewThreadReply(input:{pullRequestReviewThreadId:$id,body:$body}){comment{id}}}", &[("id", &thread), ("body", &body)])?;
            done("Replied.".to_string())
        }
        ForgeAction::Viewed { path, viewed } => {
            let id = cli.json(Program::Gh, dir, &["pr", "view", &n, "--json", "id"])?["id"].as_str().unwrap_or("").to_string();
            let mutation = if viewed { "markFileAsViewed" } else { "unmarkFileAsViewed" };
            graphql(cli, dir, &format!("mutation($id:ID!,$path:String!){{{mutation}(input:{{pullRequestId:$id,path:$path}}){{clientMutationId}}}}"), &[("id", &id), ("path", &path)])?;
            done(String::new())
        }
        ForgeAction::Close { reason } => {
            if let Some(asked) = ask(confirm, &["close", &place, noun, &n], format!("Close #{number}?"), format!("This closes the {term} without merging. You can reopen it later.")) {
                return Ok(asked);
            }
            let reason = match reason.as_str() {
                "" => None,
                "completed" | "not planned" if !pr => Some(flag("reason", &reason)),
                other => return Err(format!("No close reason {other}.")),
            };
            let mut args = vec![noun, "close", n.as_str()];
            args.extend(reason.as_deref());
            run(&args)?;
            done(format!("Closed #{number}."))
        }
        ForgeAction::Reopen => {
            run(&[noun, "reopen", &n])?;
            done(format!("Reopened #{number}."))
        }
        ForgeAction::Draft => {
            run(&["pr", "ready", &n, "--undo"])?;
            done(format!("#{number} is a draft."))
        }
        ForgeAction::Ready => {
            run(&["pr", "ready", &n])?;
            done(format!("#{number} is ready for review."))
        }
        ForgeAction::MaintainerEdits { allow } => {
            run(&["api", "--method=PATCH", &format!("repos/{{owner}}/{{repo}}/pulls/{number}"), "-F", &format!("maintainer_can_modify={allow}")])?;
            done(if allow { "Maintainers can edit the branch." } else { "Maintainers can no longer edit the branch." }.to_string())
        }
        ForgeAction::DeleteBranch => {
            let now = same_head(cli, dir, provider, number, "", "delete")?;
            let branch = deletable(number, &now)?;
            if let Some(asked) = ask_delete(confirm, dir, number, &branch) {
                return Ok(asked);
            }
            run(&["api", "--method=DELETE", &format!("repos/{{owner}}/{{repo}}/git/refs/heads/{branch}")])?;
            done(format!("Deleted {branch} on the host. Your local branch is kept."))
        }
        ForgeAction::Revert => {
            if let Some(asked) = ask(confirm, &["revert", &place, &n], format!("Open a pull request that reverts #{number}?"), "This opens a new pull request; nothing is merged yet.") {
                return Ok(asked);
            }
            let printed = run(&["pr", "revert", &n])?;
            let url = super::git::web_url(&printed);
            Ok(ForgeOutcome::made(format!("Opened a revert of #{number}."), url))
        }
        ForgeAction::ApproveWorkflows => {
            let now = same_head(cli, dir, provider, number, "", "approve")?;
            let head = now["headRefOid"].as_str().unwrap_or("");
            if let Some(asked) = ask(
                confirm,
                &["approve-workflows", &place, &n, head],
                format!("Approve the workflows of #{number} to run?"),
                "The fork's code runs in this repository's Actions with the access workflows from forks get.",
            ) {
                return Ok(asked);
            }
            let runs = cli.json(Program::Gh, dir, &["api", &format!("repos/{{owner}}/{{repo}}/actions/runs?head_sha={head}&status=action_required")])?;
            let waiting: Vec<u64> = runs["workflow_runs"].as_array().into_iter().flatten().filter_map(|run| run["id"].as_u64()).collect();
            if waiting.is_empty() {
                return Err("No workflow of this pull request waits for approval.".to_string());
            }
            for id in &waiting {
                run(&["api", "--method=POST", &format!("repos/{{owner}}/{{repo}}/actions/runs/{id}/approve")])?;
            }
            done(format!("Approved {} workflow run{}.", waiting.len(), if waiting.len() == 1 { "" } else { "s" }))
        }
    }
}

/// What the checks popover asks for beyond the list.
#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ForgeCiAction {
    /// The log of the failed steps of the run or job a check's page (`url`) belongs to.
    Logs { url: String },
    /// Runs it again; of a GitHub Actions run only its failed jobs with `failed_only`.
    Rerun { url: String, failed_only: bool },
    /// A Markdown or HTML file of the pull request at its head, for the Artifacts tab.
    Artifact { path: String },
    /// The diff of one commit, for the Code tab.
    Commit { oid: String },
}

/// The run and job a GitHub Actions page is of: `.../actions/runs/<run>/job/<job>`.
pub fn run_of(url: &str) -> Option<(String, Option<String>)> {
    let digits = |text: &str| Some(text.split(['/', '?', '#']).next()?.to_string()).filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()));
    let (_, rest) = url.split_once("/actions/runs/")?;
    let run = digits(rest)?;
    let job = rest.split_once("/job/").and_then(|(_, job)| digits(job));
    Some((run, job))
}

const LOG_LIMIT: usize = 120_000;

pub fn ci(reach: &Reach, dir: &Path, number: u64, action: ForgeCiAction) -> Result<String, String> {
    match &action {
        ForgeCiAction::Artifact { path } => return artifact(reach, dir, number, path),
        ForgeCiAction::Commit { oid } => return history::commit_diff(reach, dir, oid),
        _ => {}
    }
    reach.runs_checks()?;
    // The page names a check by its link, which is taken only when it is one of this pull request's checks.
    let check = |url: &str| match reach.provider {
        Provider::Github => Ok(json!({"detailsUrl": url, "conclusion": "FAILURE"})),
        _ => reach.checks(dir, number)?.into_iter().find(|check| !url.is_empty() && forge::check_url(check) == url).ok_or_else(|| format!("#{number} no longer has this check. Load it again.")),
    };
    match action {
        ForgeCiAction::Logs { url } => {
            let log = reach.log(dir, &check(&url)?, (usize::MAX, LOG_LIMIT))?;
            if log.text.is_empty() {
                return Ok(log.note.unwrap_or_default());
            }
            let cut = if log.cut { "[earlier lines left out]\n" } else { "" };
            Ok(format!("{cut}{}{}", log.text, log.note.map_or(String::new(), |note| format!("\n[{note}]"))))
        }
        ForgeCiAction::Rerun { url, failed_only } => {
            let said = match Run::of(reach, &check(&url)?).ok_or_else(|| reach.elsewhere())? {
                Run::Github { run, .. } if !failed_only => {
                    reach.cli.text(Program::Gh, dir, &["run", "rerun", &run], WRITE)?;
                    "Running the checks again."
                }
                // The page starts every failed job of the run together.
                Run::Github { run, .. } => {
                    reach.rerun(dir, &Run::Github { run, job: None })?;
                    "Running the failed jobs again."
                }
                run => {
                    reach.rerun(dir, &run)?;
                    if matches!(run, Run::Gitlab { .. }) { "Running the job again." } else { "Running the whole pipeline again." }
                }
            };
            Ok(said.to_string())
        }
        ForgeCiAction::Artifact { .. } | ForgeCiAction::Commit { .. } => unreachable!("read above"),
    }
}

fn artifact(reach: &Reach, dir: &Path, number: u64, path: &str) -> Result<String, String> {
    if reach.provider != Provider::Github {
        return Err(format!("Agent cannot read files of a pull request on {} yet. Open it on the host.", reach.provider.label()));
    }
    let pr = reach.cli.json(Program::Gh, dir, &["pr", "view", &number.to_string(), "--json", "headRefOid,files"])?;
    if !pr["files"].as_array().into_iter().flatten().any(|file| file["path"].as_str() == Some(path)) {
        return Err(format!("{path} is not a file of #{number}."));
    }
    let endpoint = format!("repos/{{owner}}/{{repo}}/contents/{}?ref={}", encoded(path, b"-_./~"), pr["headRefOid"].as_str().unwrap_or(""));
    let text = reach.cli.text(Program::Gh, dir, &["api", "-H", "Accept: application/vnd.github.raw", &endpoint], READ)?;
    if text.len() > 1_000_000 {
        return Err(format!("{path} is larger than 1 MB. Open it on the host."));
    }
    Ok(text)
}

/// The files of a pull request the Artifacts tab shows: Markdown and HTML that still exist at its head.
pub fn artifacts(item: &Value) -> Vec<String> {
    let shown = |path: &str| [".md", ".mdx", ".html", ".htm"].iter().any(|extension| path.to_lowercase().ends_with(extension));
    item["files"].as_array().into_iter().flatten().filter(|file| file["changeType"] != "DELETED").filter_map(|file| file["path"].as_str()).filter(|path| shown(path)).map(String::from).collect()
}

/// A template of `.github/ISSUE_TEMPLATE`: its front matter's name, title and labels, and its text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeIssueTemplate {
    pub name: String,
    pub about: String,
    pub title: String,
    pub labels: Vec<String>,
    pub body: String,
}

pub fn issue_templates(root: &Path) -> Vec<ForgeIssueTemplate> {
    let mut templates = Vec::new();
    let Ok(root) = ade_core::workspace::canonicalize(root) else { return templates };
    for folder in [".github/ISSUE_TEMPLATE", ".gitlab/issue_templates", ".forgejo/ISSUE_TEMPLATE", ".gitea/ISSUE_TEMPLATE"] {
        let Ok(directory) = ade_core::workspace::canonicalize(root.join(folder)) else { continue };
        if !directory.starts_with(&root) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(directory) else { continue };
        let mut paths: Vec<_> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .collect();
        paths.sort();
        for path in paths.into_iter().take(30) {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let mut template = issue_template(&text);
            if template.name.is_empty() {
                template.name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            }
            templates.push(template);
        }
    }
    templates
}

pub fn issue_template(text: &str) -> ForgeIssueTemplate {
    let Some((front, body)) = text.strip_prefix("---").and_then(|rest| rest.split_once("\n---")) else {
        return ForgeIssueTemplate { body: text.trim().to_string(), ..ForgeIssueTemplate::default() };
    };
    let mut template = ForgeIssueTemplate { body: body.trim().to_string(), ..ForgeIssueTemplate::default() };
    let unquote = |value: &str| value.trim().trim_matches(['"', '\'']).to_string();
    for line in front.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        match key.trim() {
            "name" => template.name = unquote(value),
            "about" => template.about = unquote(value),
            "title" => template.title = unquote(value),
            "labels" => template.labels = value.trim().trim_matches(['[', ']']).split(',').map(unquote).filter(|label| !label.is_empty()).collect(),
            _ => {}
        }
    }
    template
}

#[derive(Clone, Debug, Default, Deserialize, specta::Type)]
#[serde(default)]
pub struct ForgeIssueInput {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
}

pub fn issue_create(cli: &Cli, dir: &Path, provider: Provider, input: &ForgeIssueInput) -> Result<ForgeOutcome, String> {
    let title = input.title.trim();
    if title.is_empty() {
        return Err("The issue has no title. Nothing was filed.".to_string());
    }
    let (title, labels) = (flag("title", title), input.labels.iter().map(|label| flag("label", label)).collect::<Vec<_>>());
    let assignees: Vec<String> = input.assignees.iter().map(|login| flag("assignee", login)).collect();
    let printed = match provider {
        Provider::Github => {
            let body = flag("body", &input.body);
            let mut args = vec!["issue", "create", &title, &body];
            args.extend(labels.iter().chain(&assignees).map(String::as_str));
            cli.text(Program::Gh, dir, &args, WRITE)
        }
        Provider::Gitlab => {
            let body = flag("description", &input.body);
            let mut args = vec!["issue", "create", &title, &body, "--yes"];
            args.extend(labels.iter().chain(&assignees).map(String::as_str));
            cli.text(Program::Glab, dir, &args, WRITE)
        }
        other => return Err(format!("Agent cannot file an issue on {} yet. Nothing was filed.", other.label())),
    }
    .map_err(|error| format!("{error}\nNothing was filed; your text is kept."))?;
    let url = super::git::web_url(&printed);
    Ok(ForgeOutcome::made(format!("Filed {}.", if url.is_empty() { "the issue" } else { &url }), url))
}

/// The row facts the list shows.
pub fn checks_word(item: &Value) -> String {
    let (running, passed, failed) = forge::tally(&item["statusCheckRollup"]);
    match (running, failed) {
        (_, failed) if failed > 0 => format!("{failed} failed"),
        (running, _) if running > 0 => format!("{running} running"),
        _ if passed > 0 => "Passed".to_string(),
        _ => "No checks".to_string(),
    }
}
