//! Pull requests and issues (T3-126, T3-127, T3-131) on GitHub through `gh` and on GitLab through `glab`. GitLab's
//! JSON is turned into the fields `gh` prints, so the page and the rules of `ade_core::forge` read one shape.

use std::path::Path;

use ade_core::forge;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::confirm::{ForgeOutcome, ask};
use super::host::Provider;
use super::run::{Cli, Program, READ, WRITE};
use super::settings::ForgeSettings;
use super::{ForgeAction, ForgeKind};

const PR_LIST: &str = "createdAt,number,title,author,headRefName,baseRefName,headRefOid,isDraft,state,url,labels,reviewDecision,statusCheckRollup,mergeStateStatus,additions,deletions,updatedAt";
const ISSUE_LIST: &str = "createdAt,number,title,author,labels,updatedAt,state,url,assignees";
const PR_DETAIL: &str = "id,number,title,body,url,author,state,isDraft,headRefName,baseRefName,headRefOid,isCrossRepository,maintainerCanModify,reviewDecision,mergeStateStatus,mergeable,statusCheckRollup,reviews,comments,commits,labels,reviewRequests,assignees,files,additions,deletions,autoMergeRequest,createdAt,updatedAt,mergedAt,closedAt";
const LINKED_PR: &str = "number,title,state,url,isDraft,headRefName,baseRefName,headRefOid,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup,additions,deletions,changedFiles,files";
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
}

/// A value the user typed, as one argument that cannot be read as an option.
fn flag(name: &str, value: &str) -> String {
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
    let limit = if query.limit == 0 { 100 } else { query.limit.min(500) }.to_string();
    let filters: Vec<String> = [("search", &query.search), ("author", &query.author), ("assignee", &query.assignee), ("label", &query.label)]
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
            let mut args = vec![noun, "list", "--state", state, "--limit", &limit, "--json", fields];
            args.extend(filters.iter().map(String::as_str));
            Ok(cli.json(Program::Gh, dir, &args)?.as_array().cloned().unwrap_or_default())
        }
        Provider::Gitlab => {
            let noun = match kind {
                ForgeKind::PullRequests => "mr",
                ForgeKind::Issues => "issue",
            };
            let per_page = flag("per-page", &limit);
            let mut args = vec![noun, "list", "--output=json", &per_page];
            match state {
                "closed" => args.push("--closed"),
                "merged" => args.push("--merged"),
                "all" => args.push("--all"),
                _ => {}
            }
            args.extend(filters.iter().map(String::as_str));
            let listed = cli.json(Program::Glab, dir, &args)?;
            Ok(listed.as_array().into_iter().flatten().map(|item| from_gitlab(item, &Value::Null)).collect())
        }
        other => Err(format!("Agent cannot list {} yet. Open the repository on the host.", other.label())),
    }
}

/// A GitLab merge request or issue with its notes, in `gh`'s field names.
pub fn from_gitlab(item: &Value, notes: &Value) -> Value {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let login = |user: &Value| json!({"login": text(&user["username"])});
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
        "comments": comments, "reviews": [], "commits": [],
        "createdAt": text(&item["created_at"]), "updatedAt": text(&item["updated_at"]), "mergedAt": text(&item["merged_at"]), "closedAt": text(&item["closed_at"]),
        "autoMergeRequest": if item["merge_when_pipeline_succeeds"] == true { json!({}) } else { Value::Null },
    })
}

const THREADS: &str = "query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$number){reviewThreads(first:100){nodes{id isResolved path line comments(first:50){nodes{id author{login} body createdAt}}}} files(first:100){nodes{path viewerViewedState}}}}}";

/// One pull request or issue with everything the page shows, and its unified diff.
pub fn read(cli: &Cli, dir: &Path, provider: Provider, kind: ForgeKind, number: u64) -> Result<(Value, String), String> {
    let n = number.to_string();
    match (provider, kind) {
        (Provider::Github, ForgeKind::PullRequests) => {
            let mut pr = cli.json(Program::Gh, dir, &["pr", "view", &n, "--json", PR_DETAIL])?;
            let more =
                cli.json(Program::Gh, dir, &["api", "graphql", "-F", "owner={owner}", "-F", "repo={repo}", "-F", &format!("number={number}"), "-f", &format!("query={THREADS}")]).unwrap_or_default();
            let more = &more["data"]["repository"]["pullRequest"];
            pr["threads"] = more["reviewThreads"]["nodes"].clone();
            pr["viewed"] = more["files"]["nodes"].as_array().into_iter().flatten().filter(|file| file["viewerViewedState"] == "VIEWED").map(|file| file["path"].clone()).collect();
            pr["changedSinceViewed"] = more["files"]["nodes"].as_array().into_iter().flatten().filter(|file| file["viewerViewedState"] == "DISMISSED").map(|file| file["path"].clone()).collect();
            let patch = cli.text(Program::Gh, dir, &["pr", "diff", &n], READ).unwrap_or_default();
            Ok((pr, patch))
        }
        (Provider::Github, ForgeKind::Issues) => Ok((cli.json(Program::Gh, dir, &["issue", "view", &n, "--json", ISSUE_DETAIL])?, String::new())),
        (Provider::Gitlab, kind) => {
            let noun = if matches!(kind, ForgeKind::PullRequests) { "merge_requests" } else { "issues" };
            let item = cli.json(Program::Glab, dir, &["api", &format!("projects/:id/{noun}/{number}")])?;
            let notes = cli.json(Program::Glab, dir, &["api", &format!("projects/:id/{noun}/{number}/notes?sort=asc&per_page=100")]).unwrap_or_default();
            let mut read = from_gitlab(&item, &notes);
            let patch = if matches!(kind, ForgeKind::PullRequests) { cli.text(Program::Glab, dir, &["mr", "diff", &n], READ).unwrap_or_default() } else { String::new() };
            read["files"] = patch_files(&patch);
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
        ForgeKind::Issues => cli.json(Program::Gh, dir, &["issue", "view", &n, "--json", "number,title,state,url,assignees,comments"]),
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

/// One entry of the timeline: a commit, a comment or a review, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ForgeEvent {
    /// When, as the host wrote it (ISO 8601); they sort as text.
    pub at: String,
    /// `opened`, `commit`, `comment`, `review`, `merged` or `closed`.
    pub kind: String,
    pub author: String,
    pub text: String,
    /// A comment's id, for a reaction.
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
        events.push(event(&commit["committedDate"], "commit", &commit["authors"][0], &commit["messageHeadline"]));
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
#[derive(Clone, Debug, Deserialize, specta::Type)]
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

fn reaction(content: &str) -> Result<&'static str, String> {
    Ok(match content {
        "" | "+1" => "THUMBS_UP",
        "-1" => "THUMBS_DOWN",
        "laugh" => "LAUGH",
        "hooray" => "HOORAY",
        "confused" => "CONFUSED",
        "heart" => "HEART",
        "rocket" => "ROCKET",
        "eyes" => "EYES",
        other => return Err(format!("No reaction {other}.")),
    })
}

/// The head a merge or a review is for. When the page read an older one, new commits were pushed since: the action
/// is refused until the page loads them.
pub(super) fn same_head(cli: &Cli, dir: &Path, provider: Provider, number: u64, seen: &str, what: &str) -> Result<Value, String> {
    let now = match provider {
        Provider::Gitlab => from_gitlab(&cli.json(Program::Glab, dir, &["api", &format!("projects/:id/merge_requests/{number}")])?, &Value::Null),
        _ => cli.json(Program::Gh, dir, &["pr", "view", &number.to_string(), "--json", "number,title,headRefOid,headRefName,baseRefName,state,isCrossRepository,commits,body"])?,
    };
    let head = now["headRefOid"].as_str().unwrap_or("");
    if !seen.is_empty() && !head.is_empty() && head != seen {
        return Err(format!("New commits were pushed to #{number} since you loaded it. Click \"Load new commits\", look at them, then {what} again. Nothing was changed."));
    }
    Ok(now)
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
    let term = if pr { provider.review_term() } else { "issue" };
    let (tool, noun) = match (provider, pr) {
        (Provider::Github, true) => (Program::Gh, "pr"),
        (Provider::Github, false) => (Program::Gh, "issue"),
        (Provider::Gitlab, true) => (Program::Glab, "mr"),
        (Provider::Gitlab, false) => (Program::Glab, "issue"),
        (other, _) => return Err(format!("Agent cannot change a {term} on {} yet. Open it on the host.", other.label())),
    };
    let github = provider == Provider::Github;
    let run = |args: &[&str]| cli.text(tool, dir, args, WRITE);
    let only_github = |what: &str| if github { Ok(()) } else { Err(format!("{} cannot {what} from Agent yet. Do it on the host.", provider.label())) };
    let only_pr = |what: &str| if pr { Ok(()) } else { Err(format!("An issue has no {what}.")) };
    let done = |message: String| Ok(ForgeOutcome::done(message));
    match action {
        ForgeAction::Merge { method, auto, head } => {
            only_pr("merge")?;
            if !["squash", "merge", "rebase"].contains(&method.as_str()) {
                return Err(format!("No merge method {method}"));
            }
            let now = same_head(cli, dir, provider, number, &head, "merge")?;
            let seen = now["headRefOid"].as_str().unwrap_or("").to_string();
            let how = match (method.as_str(), auto) {
                (_, true) => "once its requirements pass",
                ("squash", _) => "as one squashed commit",
                ("rebase", _) => "by rebasing its commits",
                _ => "with a merge commit",
            };
            let detail =
                format!("This merges {} into {} {how}. It cannot be undone from Agent.", now["headRefName"].as_str().unwrap_or("the branch"), now["baseRefName"].as_str().unwrap_or("its base"));
            if let Some(asked) = ask(confirm, &["merge", &place, &n, &method, if auto { "auto" } else { "" }, &seen], format!("Merge #{number}?"), detail) {
                return Ok(asked);
            }
            if github {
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
            } else {
                let sha = flag("sha", &seen);
                let mut args = vec!["mr", "merge", &n, "--yes"];
                match method.as_str() {
                    "squash" => args.push("--squash"),
                    "rebase" => args.push("--rebase"),
                    _ => {}
                }
                if auto {
                    args.push("--auto-merge");
                }
                if !seen.is_empty() {
                    args.push(&sha);
                }
                run(&args)?;
            }
            done(if auto { format!("#{number} merges once its requirements pass.") } else { format!("Merged #{number}.") })
        }
        ForgeAction::DisableAutoMerge => {
            only_pr("merge queue")?;
            only_github("leave the merge queue")?;
            run(&["pr", "merge", &n, "--disable-auto"])?;
            done(format!("#{number} no longer merges on its own."))
        }
        ForgeAction::UpdateBranch => {
            only_pr("branch")?;
            if github {
                run(&["pr", "update-branch", &n])?;
            } else {
                run(&["mr", "rebase", &n])?;
            }
            done(format!("Updated the branch of #{number}."))
        }
        ForgeAction::Comment { body } => {
            if github {
                run(&[noun, "comment", &n, &flag("body", &body)])?;
            } else {
                run(&[noun, "note", &n, &flag("message", &body)])?;
            }
            done("Commented.".to_string())
        }
        ForgeAction::Review { verdict, body, comments, head } => {
            only_pr("review")?;
            if !["approve", "request-changes", "comment"].contains(&verdict.as_str()) {
                return Err(format!("No review verdict {verdict}"));
            }
            if !github {
                if !comments.is_empty() {
                    return Err("GitLab line comments cannot be sent from Agent yet. Your drafts are kept; send them on the host.".to_string());
                }
                match verdict.as_str() {
                    "approve" => run(&["mr", "approve", &n])?,
                    _ if body.trim().is_empty() => return Err("Write the review's text first.".to_string()),
                    _ => run(&["mr", "note", &n, &flag("message", &body)])?,
                };
                return done("Sent the review.".to_string());
            }
            if comments.is_empty() && head.is_empty() {
                run(&["pr", "review", &n, &format!("--{verdict}"), &flag("body", &body)])?;
                return done("Sent the review.".to_string());
            }
            let now = same_head(cli, dir, provider, number, &head, "send the review")?;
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
            done(format!("Sent the review with {} line comment{}.", comments.len(), if comments.len() == 1 { "" } else { "s" }))
        }
        ForgeAction::Rename { title } => {
            let edit = if github { "edit" } else { "update" };
            run(&[noun, edit, &n, &flag("title", &title)])?;
            done("Renamed.".to_string())
        }
        ForgeAction::SetBody { body } => {
            let (edit, name) = if github { ("edit", "body") } else { ("update", "description") };
            run(&[noun, edit, &n, &flag(name, &body)])?;
            done("Saved the description.".to_string())
        }
        ForgeAction::SetBase { base } => {
            only_pr("base branch")?;
            if base.trim().is_empty() || base.starts_with('-') {
                return Err(format!("\"{base}\" is not a branch."));
            }
            let (edit, name) = if github { ("edit", "base") } else { ("update", "target-branch") };
            run(&[noun, edit, &n, &flag(name, base.trim())])?;
            done(format!("#{number} now merges into {}.", base.trim()))
        }
        ForgeAction::AddReviewer { login } => {
            only_pr("reviewers")?;
            let (edit, name) = if github { ("edit", "add-reviewer") } else { ("update", "reviewer") };
            run(&[noun, edit, &n, &flag(name, &login)])?;
            done(format!("Asked {login} for a review."))
        }
        ForgeAction::RemoveReviewer { login } => {
            only_pr("reviewers")?;
            let (edit, value) = if github { ("edit", flag("remove-reviewer", &login)) } else { ("update", flag("reviewer", &format!("-{login}"))) };
            run(&[noun, edit, &n, &value])?;
            done(format!("{login} is no longer asked for a review."))
        }
        ForgeAction::AddLabel { name } => {
            let (edit, flag_name) = if github { ("edit", "add-label") } else { ("update", "label") };
            run(&[noun, edit, &n, &flag(flag_name, &name)])?;
            done(format!("Added the label {name}."))
        }
        ForgeAction::RemoveLabel { name } => {
            let (edit, flag_name) = if github { ("edit", "remove-label") } else { ("update", "unlabel") };
            run(&[noun, edit, &n, &flag(flag_name, &name)])?;
            done(format!("Removed the label {name}."))
        }
        ForgeAction::React { comment, content } => {
            only_github("add a reaction")?;
            let content = reaction(&content)?;
            graphql(cli, dir, &format!("mutation($id:ID!){{addReaction(input:{{subjectId:$id,content:{content}}}){{reaction{{content}}}}}}"), &[("id", &comment)])?;
            done("Reacted.".to_string())
        }
        ForgeAction::Resolve { thread } => {
            only_github("resolve a thread")?;
            graphql(cli, dir, "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{isResolved}}}", &[("id", &thread)])?;
            done("Resolved the thread.".to_string())
        }
        ForgeAction::Unresolve { thread } => {
            only_github("reopen a thread")?;
            graphql(cli, dir, "mutation($id:ID!){unresolveReviewThread(input:{threadId:$id}){thread{isResolved}}}", &[("id", &thread)])?;
            done("Reopened the thread.".to_string())
        }
        ForgeAction::Reply { thread, body } => {
            only_github("reply in a thread")?;
            graphql(cli, dir, "mutation($id:ID!,$body:String!){addPullRequestReviewThreadReply(input:{pullRequestReviewThreadId:$id,body:$body}){comment{id}}}", &[("id", &thread), ("body", &body)])?;
            done("Replied.".to_string())
        }
        ForgeAction::Viewed { path, viewed } => {
            only_pr("files")?;
            only_github("mark a file viewed")?;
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
                "completed" | "not planned" if github && !pr => Some(flag("reason", &reason)),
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
            only_pr("draft state")?;
            if github {
                run(&["pr", "ready", &n, "--undo"])?;
            } else {
                run(&["mr", "update", &n, "--draft"])?;
            }
            done(format!("#{number} is a draft."))
        }
        ForgeAction::Ready => {
            only_pr("draft state")?;
            if github {
                run(&["pr", "ready", &n])?;
            } else {
                run(&["mr", "update", &n, "--ready"])?;
            }
            done(format!("#{number} is ready for review."))
        }
        ForgeAction::MaintainerEdits { allow } => {
            only_pr("maintainer edits")?;
            only_github("change maintainer edits")?;
            run(&["api", "--method=PATCH", &format!("repos/{{owner}}/{{repo}}/pulls/{number}"), "-F", &format!("maintainer_can_modify={allow}")])?;
            done(if allow { "Maintainers can edit the branch." } else { "Maintainers can no longer edit the branch." }.to_string())
        }
        ForgeAction::DeleteBranch => {
            only_pr("branch")?;
            only_github("delete the branch")?;
            let now = same_head(cli, dir, provider, number, "", "delete")?;
            let branch = now["headRefName"].as_str().unwrap_or("").to_string();
            if now["state"] == "OPEN" {
                return Err(format!("#{number} is still open. Merge or close it before deleting {branch}."));
            }
            if now["isCrossRepository"] == true || branch.is_empty() {
                return Err("The branch is in a fork, which only its owner can delete.".to_string());
            }
            if let Some(asked) = ask(
                confirm,
                &["delete-branch", &place, &n, &branch],
                format!("Delete the branch {branch}?"),
                format!("This deletes {branch} on the host. Your local branch stays. Commits that are in no other branch can be lost."),
            ) {
                return Ok(asked);
            }
            run(&["api", "--method=DELETE", &format!("repos/{{owner}}/{{repo}}/git/refs/heads/{branch}")])?;
            done(format!("Deleted {branch} on the host. Your local branch is kept."))
        }
        ForgeAction::Revert => {
            only_pr("revert")?;
            only_github("open a revert")?;
            if let Some(asked) = ask(confirm, &["revert", &place, &n], format!("Open a pull request that reverts #{number}?"), "This opens a new pull request; nothing is merged yet.") {
                return Ok(asked);
            }
            let printed = run(&["pr", "revert", &n])?;
            let url = super::git::web_url(&printed);
            Ok(ForgeOutcome::made(format!("Opened a revert of #{number}."), url))
        }
        ForgeAction::ApproveWorkflows => {
            only_pr("workflows")?;
            only_github("approve fork workflows")?;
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
    /// The log of the failed steps of the run a check's page (`url`) belongs to.
    Logs { url: String },
    /// Runs it again; only its failed jobs with `failed_only`.
    Rerun { url: String, failed_only: bool },
    /// A Markdown or HTML file of the pull request at its head, for the Artifacts tab.
    Artifact { path: String },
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

pub fn ci(cli: &Cli, dir: &Path, provider: Provider, number: u64, action: ForgeCiAction) -> Result<String, String> {
    if provider != Provider::Github {
        return Err(format!("Agent cannot read or rerun {} pipelines yet. Open the check on the host.", provider.label()));
    }
    let run_id = |url: &str| run_of(url).ok_or_else(|| "This check did not run on GitHub Actions, so Agent cannot read or rerun it. Open the check's page.".to_string());
    match action {
        ForgeCiAction::Logs { url } => {
            let (run, job) = run_id(&url)?;
            let job = job.map(|job| flag("job", &job));
            let mut args = vec!["run", "view"];
            match &job {
                Some(job) => args.push(job),
                None => args.push(&run),
            }
            args.push("--log-failed");
            let log = cli.text(Program::Gh, dir, &args, WRITE)?;
            if log.trim().is_empty() {
                return Ok("The run has no failed step, or its log is no longer kept.".to_string());
            }
            // The end of a log says why it failed.
            let start = log.len().saturating_sub(LOG_LIMIT);
            let start = (start..log.len()).find(|at| log.is_char_boundary(*at)).unwrap_or(0);
            Ok(if start > 0 { format!("[earlier lines left out]\n{}", &log[start..]) } else { log })
        }
        ForgeCiAction::Rerun { url, failed_only } => {
            let (run, _) = run_id(&url)?;
            let mut args = vec!["run", "rerun", run.as_str()];
            if failed_only {
                args.push("--failed");
            }
            cli.text(Program::Gh, dir, &args, WRITE)?;
            Ok(if failed_only { "Running the failed jobs again.".to_string() } else { "Running the checks again.".to_string() })
        }
        ForgeCiAction::Artifact { path } => {
            let pr = cli.json(Program::Gh, dir, &["pr", "view", &number.to_string(), "--json", "headRefOid,files"])?;
            if !pr["files"].as_array().into_iter().flatten().any(|file| file["path"].as_str() == Some(path.as_str())) {
                return Err(format!("{path} is not a file of #{number}."));
            }
            let encoded: String = path.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_./~".contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect();
            let endpoint = format!("repos/{{owner}}/{{repo}}/contents/{encoded}?ref={}", pr["headRefOid"].as_str().unwrap_or(""));
            let text = cli.text(Program::Gh, dir, &["api", "-H", "Accept: application/vnd.github.raw", &endpoint], READ)?;
            if text.len() > 1_000_000 {
                return Err(format!("{path} is larger than 1 MB. Open it on the host."));
            }
            Ok(text)
        }
    }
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
    let Ok(root) = root.canonicalize() else { return templates };
    for folder in [".github/ISSUE_TEMPLATE", ".gitlab/issue_templates", ".forgejo/ISSUE_TEMPLATE", ".gitea/ISSUE_TEMPLATE"] {
        let Ok(directory) = root.join(folder).canonicalize() else { continue };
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

/// The row facts the list shows, worked out as the gpui ADE's row does.
pub fn checks_word(item: &Value) -> String {
    let (running, passed, failed) = forge::tally(&item["statusCheckRollup"]);
    match (running, failed) {
        (_, failed) if failed > 0 => format!("{failed} failed"),
        (running, _) if running > 0 => format!("{running} running"),
        _ if passed > 0 => "Passed".to_string(),
        _ => "No checks".to_string(),
    }
}
