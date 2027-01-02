//! Pull requests, their watches and issues through gt's account for the repository host.
use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use crate::forge::{
    ForgeAction, ForgeKind, ForgeQuery, Reach,
    bitbucket::joined,
    confirm::{ForgeOutcome, ask},
    git::NewPull,
    pr,
    run::{Program, READ, WRITE},
};

fn repository(repo: &str) -> Result<(&str, &str), String> {
    let (host, slug) = repo.split_once('/').ok_or("Missing Forgejo repository.")?;
    let valid = |part: &str| !matches!(part, "" | "." | "..") && part.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c));
    if !valid(host) || slug.split('/').count() != 2 || !slug.split('/').all(valid) {
        return Err("Invalid Forgejo host or repository.".into());
    }
    Ok((host, slug))
}

/// What the API answers at `path`: JSON, or the text of a diff.
fn text(reach: &Reach, dir: &Path, path: &str) -> Result<String, String> {
    call(reach, dir, "GET", path, None)
}

fn api(reach: &Reach, dir: &Path, method: &str, path: &str, data: Option<&Value>) -> Result<Value, String> {
    let answer = call(reach, dir, method, path, data)?;
    if method == "GET" { serde_json::from_str(&answer).map_err(|error| format!("gt api printed no JSON: {error}")) } else { Ok(serde_json::from_str(&answer).unwrap_or(Value::Null)) }
}

fn call(reach: &Reach, dir: &Path, method: &str, path: &str, data: Option<&Value>) -> Result<String, String> {
    let (host, _) = repository(&reach.repo)?;
    let base = format!("https://{host}");
    let url = format!("{base}/api/v1/{path}");
    let mut args = vec!["api", "--host", &base];
    if let Some(setting) = reach.settings.hosts.iter().find(|setting| setting.host.eq_ignore_ascii_case(host) && !setting.account.is_empty()) {
        args.extend(["--user", &setting.account]);
    }
    args.extend(["--method", method, &url]);
    if method == "GET" {
        return reach.cli.text(Program::Gt, dir, &args, READ);
    }
    // Keep user text out of argv and out of the diagnostics of a failed command.
    let input = data.map(Value::to_string);
    if input.is_some() {
        args.extend(["--header", "Content-Type: application/json", "--input", "-"]);
    }
    let output = reach.cli.run(Program::Gt, dir, &args, input.as_deref().map(str::as_bytes), WRITE)?;
    if !output.status.success() {
        // Only the server's own words: what gt prints of a failed call may hold what the user wrote.
        let said = serde_json::from_slice::<Value>(&output.stdout).ok().and_then(|reply| reply["message"].as_str().map(|said| format!(" It said: {}", said.chars().take(300).collect::<String>())));
        return Err(format!("Forgejo rejected the change on {host}.{} Check it and your write access before retrying.", said.unwrap_or_default()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(super) fn create_issue(reach: &Reach, dir: &Path, input: &super::ForgeIssueInput) -> Result<ForgeOutcome, String> {
    let (host, slug) = repository(&reach.repo)?;
    let title = input.title.trim();
    if title.is_empty() {
        return Err("The issue has no title. Nothing was filed.".into());
    }
    let mut payload = json!({"title":title,"body":input.body});
    if !input.assignees.is_empty() {
        payload["assignees"] = json!(input.assignees);
    }
    if !input.labels.is_empty() {
        let labels = pages(&format!("repos/{slug}/labels"), &mut |url| get(reach, dir, url))?;
        let ids = input.labels.iter().map(|name| label_id(&labels, name)).collect::<Result<BTreeSet<_>, _>>()?;
        payload["labels"] = json!(ids);
    }
    let result = api(reach, dir, "POST", &format!("repos/{slug}/issues"), Some(&payload))?;
    let Some(number) = result["number"].as_u64().filter(|n| *n > 0) else {
        return Ok(ForgeOutcome::done("Forgejo accepted the request. Refresh the issue list to find your issue."));
    };
    let url = format!("https://{host}/{slug}/issues/{number}");
    Ok(ForgeOutcome::made(format!("Filed {url}."), url))
}

/// Opens the pull request and returns its page. A title that starts with `WIP:` is what Forgejo reads as a draft.
pub(super) fn create_pull(reach: &Reach, dir: &Path, new: &NewPull) -> Result<String, String> {
    let (host, slug) = repository(&reach.repo)?;
    let title = if new.draft { format!("WIP: {}", new.title) } else { new.title.to_string() };
    let made = api(reach, dir, "POST", &format!("repos/{slug}/pulls"), Some(&json!({"title":title,"body":new.body,"head":new.head,"base":new.base})))?;
    let number = made["number"].as_u64().filter(|number| *number > 0).ok_or("Forgejo named no pull request. Look for it on the host.")?;
    Ok(format!("https://{host}/{slug}/pulls/{number}"))
}

pub(super) fn get(reach: &Reach, dir: &Path, path: &str) -> Result<Value, String> {
    api(reach, dir, "GET", path, None)
}

pub(super) fn commit_diff(reach: &Reach, dir: &Path, oid: &str) -> Result<String, String> {
    let (_, slug) = repository(&reach.repo)?;
    text(reach, dir, &format!("repos/{slug}/git/commits/{oid}.diff"))
}

fn issue_at(path: &str, number: u64, get: impl FnOnce(&str) -> Result<Value, String>) -> Result<Value, String> {
    let issue = get(path)?;
    if issue["number"].as_u64() != Some(number) || !issue["pull_request"].is_null() {
        return Err("Open the issue again. This number does not identify an issue.".into());
    }
    Ok(issue)
}

/// A change to be sent: its method, its path, its body and what is said once it was taken.
type Change = (&'static str, String, Option<Value>, &'static str);

/// The changes a pull request and an issue share, since Forgejo keeps both as issues. `None` for any other.
fn shared(reach: &Reach, dir: &Path, root: &str, number: u64, item: &Value, action: &ForgeAction) -> Result<Option<Change>, String> {
    let path = format!("{root}/issues/{number}");
    let id = |comment: &str| comment.parse::<u64>().map_err(|_| "Invalid comment.".to_string());
    Ok(Some(match action {
        ForgeAction::Comment { body } => ("POST", format!("{path}/comments"), Some(json!({"body":body})), "Commented."),
        ForgeAction::EditComment { comment, body, .. } => ("PATCH", format!("{root}/issues/comments/{}", id(comment)?), Some(json!({"body":body})), "Saved the comment."),
        ForgeAction::AddLabel { name } => {
            let mut labels = pages(&format!("{root}/labels"), &mut |url| get(reach, dir, url))?;
            // A person's repository has no organization to ask.
            let owner = root.split('/').nth(1).unwrap_or_default();
            labels.extend(pages(&format!("orgs/{owner}/labels"), &mut |url| get(reach, dir, url)).unwrap_or_default());
            ("POST", format!("{path}/labels"), Some(json!({"labels":[label_id(&labels, name)?]})), "Added the label.")
        }
        ForgeAction::RemoveLabel { name } => {
            let labels = item["labels"].as_array().map_or(&[][..], Vec::as_slice);
            let id = label_id(labels, name)?;
            // Forgejo does not take an organization's label off by its id, so the others are set instead.
            let ours = pages(&format!("{root}/labels"), &mut |url| get(reach, dir, url))?.iter().any(|label| label["id"] == id);
            if ours {
                ("DELETE", format!("{path}/labels/{id}"), None, "Removed the label.")
            } else {
                let left: Vec<&Value> = labels.iter().map(|label| &label["id"]).filter(|each| **each != id).collect();
                ("PUT", format!("{path}/labels"), Some(json!({"labels":left})), "Removed the label.")
            }
        }
        ForgeAction::React { comment, content, remove } => {
            let (content, ..) = pr::reaction(content)?;
            let (method, said) = if *remove { ("DELETE", "Removed the reaction.") } else { ("POST", "Reacted.") };
            (method, format!("{root}/issues/comments/{}/reactions", id(comment)?), Some(json!({"content":content})), said)
        }
        _ => return Ok(None),
    }))
}

pub(super) fn edit_issue(reach: &Reach, dir: &Path, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let (_, slug) = repository(&reach.repo)?;
    let root = format!("repos/{slug}");
    let path = format!("{root}/issues/{number}");
    let issue = issue_at(&path, number, |url| get(reach, dir, url))?;
    if let ForgeAction::React { comment, .. } | ForgeAction::EditComment { comment, .. } = &action {
        let comments = get(reach, dir, &format!("{path}/comments"))?;
        let id = comment.parse::<u64>().ok();
        if id.is_none() || !comments.as_array().into_iter().flatten().any(|entry| entry["id"].as_u64() == id) {
            return Err("This comment is no longer on the issue.".into());
        }
    }
    let change = match shared(reach, dir, &root, number, &issue, &action)? {
        Some(change) => change,
        None => match action {
            ForgeAction::Rename { title } => ("PATCH", path, Some(json!({"title":title})), "Renamed."),
            ForgeAction::SetBody { body } => ("PATCH", path, Some(json!({"body":body})), "Saved the description."),
            ForgeAction::AddAssignee { ref login } | ForgeAction::RemoveAssignee { ref login } => {
                // Forgejo takes the whole list, so the change is made on the one it has now.
                let adds = matches!(action, ForgeAction::AddAssignee { .. });
                let now = issue["assignees"].as_array().into_iter().flatten().filter_map(|user| user["login"].as_str());
                let mut all: Vec<&str> = now.filter(|each| !each.eq_ignore_ascii_case(login.trim())).collect();
                if adds {
                    all.push(login.trim());
                }
                ("PATCH", path, Some(json!({"assignees":all})), if adds { "Changed the assignees." } else { "Removed the assignee." })
            }
            ForgeAction::Close { reason } if reason.is_empty() && issue["state"] == "open" => {
                let revision = issue["updated_at"].as_str().unwrap_or_default();
                if let Some(question) = ask(confirm, &["close", &dir.to_string_lossy(), &reach.repo, &path, revision], format!("Close #{number}?"), "You can reopen the issue later.") {
                    return Ok(question);
                }
                ("PATCH", path, Some(json!({"state":"closed"})), "Closed the issue.")
            }
            ForgeAction::Reopen if issue["state"] == "closed" => ("PATCH", path, Some(json!({"state":"open"})), "Reopened the issue."),
            _ => return Err("This action is unavailable for the current Forgejo issue.".into()),
        },
    };
    let (method, endpoint, payload, message) = change;
    api(reach, dir, method, &endpoint, payload.as_ref())?;
    Ok(ForgeOutcome::done(message))
}

/// The pull request as it is now, without its checks or conversation.
pub(super) fn now(reach: &Reach, dir: &Path, number: u64) -> Result<Value, String> {
    let (host, slug) = repository(&reach.repo)?;
    summary(host, slug, number, ForgeKind::PullRequests, &get(reach, dir, &format!("repos/{slug}/pulls/{number}"))?)
}

pub(super) fn act(reach: &Reach, dir: &Path, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let (_, slug) = repository(&reach.repo)?;
    let root = format!("repos/{slug}");
    let path = format!("{root}/pulls/{number}");
    let item = now(reach, dir, number)?;
    if let Some((method, endpoint, payload, message)) = shared(reach, dir, &root, number, &item, &action)? {
        api(reach, dir, method, &endpoint, payload.as_ref())?;
        return Ok(ForgeOutcome::done(message));
    }
    let (method, endpoint, payload, message) = match action {
        ForgeAction::Merge { method, auto, head } => {
            let item = pr::unmoved(item, number, &head, "merge")?;
            if let Some(asked) = pr::ask_merge(confirm, dir, number, (&method, auto), &item) {
                return Ok(asked);
            }
            // Forgejo's own page takes this from the repository's settings; its API wants it said.
            let delete = get(reach, dir, &root)?["default_delete_branch_after_merge"] == true;
            let mut payload = json!({"Do":method,"delete_branch_after_merge":delete,"head_commit_id":item["headRefOid"]});
            if auto {
                payload["merge_when_checks_succeed"] = json!(true);
            }
            if let Err(error) = api(reach, dir, "POST", &format!("{path}/merge"), Some(&payload)) {
                // Forgejo merges before it deletes the branch, so a refused deletion still merged.
                if !(delete && now(reach, dir, number).is_ok_and(|item| item["state"] == "MERGED")) {
                    return Err(error);
                }
            }
            return Ok(pr::merged(number, auto));
        }
        ForgeAction::DisableAutoMerge => ("DELETE", format!("{path}/merge"), None, format!("#{number} no longer merges on its own.")),
        ForgeAction::UpdateBranch => ("POST", format!("{path}/update?style=merge"), None, format!("Updated the branch of #{number}.")),
        ForgeAction::Rename { title } => ("PATCH", path, Some(json!({"title":title})), "Renamed.".into()),
        ForgeAction::SetBody { body } => ("PATCH", path, Some(json!({"body":body})), "Saved the description.".into()),
        ForgeAction::AddReviewer { login } => ("POST", format!("{path}/requested_reviewers"), Some(json!({"reviewers":[login.trim()]})), format!("Asked {login} for a review.")),
        ForgeAction::RemoveReviewer { login } => ("DELETE", format!("{path}/requested_reviewers"), Some(json!({"reviewers":[login.trim()]})), format!("{login} is no longer asked for a review.")),
        ForgeAction::Close { .. } => {
            if let Some(asked) = pr::ask_close(confirm, dir, number, "You can reopen it later.") {
                return Ok(asked);
            }
            ("PATCH", path, Some(json!({"state":"closed"})), format!("Closed #{number}."))
        }
        ForgeAction::Reopen => ("PATCH", path, Some(json!({"state":"open"})), format!("Reopened #{number}.")),
        ForgeAction::Review { verdict, body, comments, head } => {
            let item = pr::unmoved(item, number, &head, "send the review")?;
            if verdict != "approve" && body.trim().is_empty() && comments.is_empty() {
                return Err("Write the review's text first.".into());
            }
            let event = match verdict.as_str() {
                "approve" => "APPROVED",
                "request-changes" => "REQUEST_CHANGES",
                _ => "COMMENT",
            };
            let drafts: Vec<Value> = comments
                .iter()
                .map(|comment| {
                    let (old, new) = if comment.side == "old" { (comment.line, 0) } else { (0, comment.line) };
                    json!({"path":comment.path,"body":comment.body,"old_position":old,"new_position":new})
                })
                .collect();
            let review = json!({"event":event,"body":body,"commit_id":item["headRefOid"],"comments":drafts});
            api(reach, dir, "POST", &format!("{path}/reviews"), Some(&review)).map_err(|error| format!("{error}\nYour draft comments are kept."))?;
            return Ok(ForgeOutcome::done("Sent the review."));
        }
        _ => return Err("Do it on the host: Agent cannot from here.".into()),
    };
    api(reach, dir, method, &endpoint, payload.as_ref())?;
    Ok(ForgeOutcome::done(message))
}

fn label_id(labels: &[Value], name: &str) -> Result<u64, String> {
    labels.iter().find(|row| row["name"] == name).and_then(|row| row["id"].as_u64()).ok_or_else(|| "Choose an existing label.".into())
}

fn pages(path: &str, get: &mut impl FnMut(&str) -> Result<Value, String>) -> Result<Vec<Value>, String> {
    let separator = if path.contains('?') { '&' } else { '?' };
    let mut items = Vec::new();
    for page in 1..=20 {
        let reply = get(&format!("{path}{separator}limit=50&page={page}"))?;
        let rows = reply.as_array().ok_or("Invalid Forgejo page.")?;
        items.extend_from_slice(rows);
        if rows.len() < 50 {
            return Ok(items);
        }
    }
    Err("Forgejo returned too many pages for a complete watch snapshot.".into())
}

pub(super) fn read(repo: &str, number: u64, mut get: impl FnMut(&str) -> Result<Value, String>) -> Result<Value, String> {
    let (host, slug) = repository(repo)?;
    let root = format!("repos/{slug}");
    let path = format!("{root}/pulls/{number}");
    let pull = get(&path)?;
    let mut result = summary(host, slug, number, ForgeKind::PullRequests, &pull)?;
    // A deleted head after a merge must not prevent the final notification.
    if result["state"] != "OPEN" {
        return Ok(result);
    }
    result["statusCheckRollup"] = checks(&root, &pull, &mut get)?;
    // Forgejo lists every comment at once, whatever page is asked for.
    let comments = get(&format!("{root}/issues/{number}/comments"))?;
    let reviews = pages(&format!("{path}/reviews"), &mut get)?;
    result["comments"] = comments.as_array().ok_or("Invalid Forgejo comments.")?.iter().map(note).collect();
    result["reviews"] = submitted(&reviews);
    Ok(result)
}

fn submitted(reviews: &[Value]) -> Value {
    reviews.iter().filter(|review| review["state"] != "PENDING").map(note).collect()
}

/// The newest status of each check on the pull request's head.
fn checks(root: &str, pull: &Value, get: &mut impl FnMut(&str) -> Result<Value, String>) -> Result<Value, String> {
    let sha = pull["head"]["sha"].as_str().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("Invalid Forgejo head revision.")?;
    let statuses = pages(&format!("{root}/statuses/{sha}?sort=recentupdate"), get)?;
    let mut contexts = BTreeSet::new();
    let mut checks = Vec::new();
    for status in statuses {
        let name = status["context"].as_str().ok_or("Missing Forgejo check name.")?;
        if contexts.insert(name.to_owned()) {
            let state = match status["status"].as_str().or(status["state"].as_str()) {
                Some("success") => "SUCCESS",
                Some("failure" | "failed") => "FAILURE",
                Some("error") => "ERROR",
                Some("warning") => "NEUTRAL",
                Some("skipped") => "SKIPPED",
                _ => "PENDING",
            };
            checks.push(json!({"context":name,"state":state,"targetUrl":status["target_url"]}));
        }
    }
    Ok(Value::Array(checks))
}

/// The pull request or issue with everything the page shows, and its unified diff. A part the server does not answer
/// is left out or says so; what a merge depends on fails the read.
pub(super) fn page(reach: &Reach, dir: &Path, kind: ForgeKind, number: u64) -> Result<(Value, String), String> {
    let (host, slug) = repository(&reach.repo)?;
    let root = format!("repos/{slug}");
    let talk = format!("{root}/issues/{number}/comments");
    let get = |path: &str| get(reach, dir, path);
    let me = get("user").ok().and_then(|user| user["login"].as_str().map(String::from)).unwrap_or_default();
    if kind == ForgeKind::Issues {
        let mut issue = item(reach, dir, kind, number)?;
        with_reactions(&root, &me, issue["comments"].as_array_mut().into_iter().flatten().collect(), &get);
        return Ok((issue, String::new()));
    }
    let path = format!("{root}/pulls/{number}");
    let pull = get(&path)?;
    let mut result = summary(host, slug, number, kind, &pull)?;
    let (checks, comments, reviews, commits, events, patch) = std::thread::scope(|scope| {
        let checks = scope.spawn(|| checks(&root, &pull, &mut |path: &str| get(path)));
        let comments = scope.spawn(|| get(&talk));
        let reviews = scope.spawn(|| pages(&format!("{path}/reviews"), &mut |path: &str| get(path)));
        let commits = scope.spawn(|| pages(&format!("{path}/commits?files=false&verification=false"), &mut |path: &str| get(path)));
        let events = scope.spawn(|| if pull["state"] == "open" { pages(&format!("{root}/issues/{number}/timeline"), &mut |path: &str| get(path)) } else { Ok(Vec::new()) });
        let patch = scope.spawn(|| text(reach, dir, &format!("{path}.diff")));
        (joined(checks.join()), joined(comments.join()), joined(reviews.join()), joined(commits.join()), joined(events.join()), joined(patch.join()))
    });
    result["statusCheckRollup"] = if pull["state"] == "open" { checks? } else { checks.unwrap_or_else(|_| json!([])) };
    let reviews = reviews?;
    result["reviews"] = submitted(&reviews);
    result["comments"] = comments?.as_array().into_iter().flatten().map(note).collect();
    result["commits"] = commits
        .unwrap_or_default()
        .iter()
        .map(|commit| {
            let headline = commit["commit"]["message"].as_str().unwrap_or_default().lines().next().unwrap_or_default();
            let author = commit["author"]["login"].as_str().or(commit["commit"]["author"]["name"].as_str());
            json!({"oid":commit["sha"],"messageHeadline":headline,"committedDate":commit["commit"]["committer"]["date"],"authors":[{"login":author,"avatarUrl":commit["author"]["avatar_url"]}]})
        })
        .collect();
    // Only the timeline says whether a merge waits for the checks.
    let scheduled = events.unwrap_or_default().iter().rev().find_map(|event| match event["type"].as_str() {
        Some("pull_scheduled_merge") => Some(true),
        Some("pull_cancel_scheduled_merge") => Some(false),
        _ => None,
    });
    if scheduled == Some(true) {
        result["autoMergeRequest"] = json!({});
    }
    let mut threads = Vec::new();
    for review in reviews.iter().filter(|review| review["state"] != "PENDING" && review["comments_count"].as_u64().is_some_and(|count| count > 0)) {
        let inline = get(&format!("{path}/reviews/{}/comments", review["id"]))?;
        threads.extend(inline.as_array().into_iter().flatten().map(|comment| {
            let line = ["position", "original_position"].iter().find_map(|field| comment[*field].as_u64().filter(|line| *line > 0));
            json!({"id":comment["id"].to_string(),"isResolved":comment["resolver"].is_object(),"path":comment["path"],"line":line,"comments":{"nodes":[note(comment)]}})
        }));
    }
    result["threads"] = json!(threads);
    let (mut written, mut inline) = (result["comments"].take(), result["threads"].take());
    let of_threads = inline.as_array_mut().into_iter().flatten().flat_map(|thread| thread["comments"]["nodes"].as_array_mut().into_iter().flatten());
    with_reactions(&root, &me, written.as_array_mut().into_iter().flatten().chain(of_threads).collect(), &get);
    (result["comments"], result["threads"]) = (written, inline);
    let patch = patch.unwrap_or_else(|error| {
        result["patchError"] = json!(error);
        String::new()
    });
    result["files"] = pr::patch_files(&patch);
    Ok((result, patch))
}

/// Adds the viewer's part to each comment. Forgejo tells the reactions of one comment at a time, so the newest forty
/// are asked for.
fn with_reactions(root: &str, me: &str, comments: Vec<&mut Value>, get: &(impl Fn(&str) -> Result<Value, String> + Sync)) {
    let old = comments.len().saturating_sub(40);
    let mut comments = comments;
    for comment in &mut comments {
        if !me.is_empty() {
            comment["viewerCanUpdate"] = json!(comment["author"]["login"].as_str().is_some_and(|login| login.eq_ignore_ascii_case(me)));
        }
    }
    for some in comments[old..].chunks_mut(8) {
        std::thread::scope(|scope| {
            for comment in some.iter_mut() {
                scope.spawn(move || {
                    let Ok(given) = get(&format!("{root}/issues/comments/{}/reactions", comment["id"].as_str().unwrap_or_default())) else { return };
                    let given: Vec<(&str, &str)> =
                        given.as_array().into_iter().flatten().filter_map(|each| Some((pr::reaction(each["content"].as_str()?).ok()?.1, each["user"]["login"].as_str().unwrap_or_default()))).collect();
                    comment["reactionGroups"] = pr::reaction_groups(&given, me);
                });
            }
        });
    }
}

fn note(entry: &Value) -> Value {
    json!({"author":{"login":entry["user"]["login"],"avatarUrl":entry["user"]["avatar_url"]},"body":entry["body"],"createdAt":entry["created_at"],
           "submittedAt":entry["submitted_at"],"state":match entry["state"].as_str() { Some("REQUEST_CHANGES") => json!("CHANGES_REQUESTED"), Some("COMMENT") => json!("COMMENTED"), _ => entry["state"].clone() },"id":entry["id"].as_u64().map(|id| id.to_string())})
}

fn noun(kind: ForgeKind) -> &'static str {
    if kind == ForgeKind::PullRequests { "pulls" } else { "issues" }
}

fn summary(host: &str, slug: &str, number: u64, kind: ForgeKind, item: &Value) -> Result<Value, String> {
    let state = match (item["merged"].as_bool(), item["state"].as_str()) {
        (Some(true), _) => "MERGED",
        (_, Some("closed")) => "CLOSED",
        (_, Some("open")) => "OPEN",
        _ => return Err("Missing Forgejo item state.".into()),
    };
    // Forgejo says "not mergeable" of a draft too.
    let conflicts = item["mergeable"] == false && item["draft"] != true && state == "OPEN";
    let merge = if conflicts {
        "DIRTY"
    } else if item["mergeable"] == true {
        "CLEAN"
    } else {
        "UNKNOWN"
    };
    Ok(json!({"state":state,"number":number,"mergeable":if conflicts { "CONFLICTING" } else { "UNKNOWN" },"mergeStateStatus":merge,
        "reviewRequests":item["requested_reviewers"],"isCrossRepository":item["head"]["repo"]["full_name"]!=item["base"]["repo"]["full_name"],"additions":item["additions"],"deletions":item["deletions"],"url":format!("https://{host}/{slug}/{}/{number}",noun(kind)),
        "headRefOid":item["head"]["sha"],"headRefName":item["head"]["ref"],"baseRefName":item["base"]["ref"],
        "title":item["title"],"body":item["body"],"author":item["user"],"labels":item["labels"],"assignees":item["assignees"],
        "createdAt":item["created_at"],"updatedAt":item["updated_at"],"closedAt":item["closed_at"],"mergedAt":item["merged_at"],
        "isDraft":item["draft"]==true,"commentCount":item["comments"]}))
}

pub(super) fn item(reach: &Reach, dir: &Path, kind: ForgeKind, number: u64) -> Result<Value, String> {
    if kind == ForgeKind::PullRequests {
        return read(&reach.repo, number, |path| get(reach, dir, path));
    }
    let (host, slug) = repository(&reach.repo)?;
    let path = format!("repos/{slug}/issues/{number}");
    let issue = issue_at(&path, number, |url| get(reach, dir, url))?;
    let mut result = summary(host, slug, number, kind, &issue)?;
    result["comments"] = get(reach, dir, &format!("{path}/comments"))?.as_array().into_iter().flatten().map(note).collect();
    Ok(result)
}

pub(super) fn list(reach: &Reach, dir: &Path, kind: ForgeKind, query: &ForgeQuery) -> Result<Vec<Value>, String> {
    let (host, slug) = repository(&reach.repo)?;
    let state = match query.state.as_str() {
        "" | "open" => "open",
        "closed" => "closed",
        "merged" if kind == ForgeKind::PullRequests => "closed",
        "all" => "all",
        _ => return Err("Unsupported Forgejo state.".into()),
    };
    let limit = if query.limit == 0 { 100 } else { query.limit.min(500) } as usize;
    let mut rows = Vec::new();
    let search = query.search.trim().to_lowercase();
    for page in 1..=20 {
        let path = format!("repos/{slug}/{}?state={state}&limit=50&page={page}", noun(kind));
        let reply = get(reach, dir, &path)?;
        let items = reply.as_array().ok_or("Invalid Forgejo list.")?;
        for entry in items {
            if kind == ForgeKind::Issues && !entry["pull_request"].is_null() {
                continue;
            }
            let number = entry["number"].as_u64().ok_or("Missing Forgejo item number.")?;
            let row = summary(host, slug, number, kind, entry)?;
            let matches = |field: &Value, value: &str| value.trim().is_empty() || field.as_str().is_some_and(|s| s.eq_ignore_ascii_case(value.trim()));
            let tagged = |field: &str, key: &str, value: &str| value.trim().is_empty() || entry[field].as_array().into_iter().flatten().any(|tag| matches(&tag[key], value));
            if (query.state == "merged" && row["state"] != "MERGED")
                || (query.state == "closed" && row["state"] == "MERGED")
                || !matches(&entry["user"]["login"], &query.author)
                || !tagged("labels", "name", &query.label)
                || !tagged("assignees", "login", &query.assignee)
                || !tagged("requested_reviewers", "login", &query.reviewer)
                || (!search.is_empty() && search != format!("#{number}") && !["title", "body"].iter().any(|key| entry[*key].as_str().is_some_and(|s| s.to_lowercase().contains(&search))))
            {
                continue;
            }
            rows.push(row);
            if rows.len() == limit {
                return Ok(rows);
            }
        }
        if items.len() < 50 {
            return Ok(rows);
        }
    }
    Err("Forgejo search exceeded 1,000 items. Narrow the search.".into())
}
