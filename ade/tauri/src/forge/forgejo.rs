//! Read watches and manage issues through gt's account for the repository host.
use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use crate::forge::{
    ForgeAction, ForgeKind, ForgeQuery, Reach,
    confirm::{ForgeOutcome, ask},
    run::{Program, WRITE},
};

fn repository(repo: &str) -> Result<(&str, &str), String> {
    let (host, slug) = repo.split_once('/').ok_or("Missing Forgejo repository.")?;
    let valid = |part: &str| !matches!(part, "" | "." | "..") && part.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c));
    if !valid(host) || slug.split('/').count() != 2 || !slug.split('/').all(valid) {
        return Err("Invalid Forgejo host or repository.".into());
    }
    Ok((host, slug))
}

fn api(reach: &Reach, dir: &Path, method: &str, path: &str, data: Option<&Value>) -> Result<Value, String> {
    let (host, _) = repository(&reach.repo)?;
    let base = format!("https://{host}");
    let url = format!("{base}/api/v1/{path}");
    let mut args = vec!["api", "--host", &base];
    if let Some(setting) = reach.settings.hosts.iter().find(|setting| setting.host.eq_ignore_ascii_case(host) && !setting.account.is_empty()) {
        args.extend(["--user", &setting.account]);
    }
    args.extend(["--method", method, &url]);
    if method == "GET" {
        return reach.cli.json(Program::Gt, dir, &args);
    }
    // Keep user text out of argv and out of the diagnostics of a failed command.
    let input = data.map(Value::to_string);
    if input.is_some() {
        args.extend(["--header", "Content-Type: application/json", "--input", "-"]);
    }
    let output = reach.cli.run(Program::Gt, dir, &args, input.as_deref().map(str::as_bytes), WRITE)?;
    if !output.status.success() {
        return Err(format!("Forgejo rejected the change on {host}. Check the issue and your write access before retrying."));
    }
    Ok(serde_json::from_slice(&output.stdout).unwrap_or(Value::Null))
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

pub(super) fn get(reach: &Reach, dir: &Path, path: &str) -> Result<Value, String> {
    api(reach, dir, "GET", path, None)
}

fn issue_at(path: &str, number: u64, get: impl FnOnce(&str) -> Result<Value, String>) -> Result<Value, String> {
    let issue = get(path)?;
    if issue["number"].as_u64() != Some(number) || !issue["pull_request"].is_null() {
        return Err("Open the issue again. This number does not identify an issue.".into());
    }
    Ok(issue)
}

pub(super) fn edit_issue(reach: &Reach, dir: &Path, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let (_, slug) = repository(&reach.repo)?;
    let root = format!("repos/{slug}");
    let path = format!("{root}/issues/{number}");
    let issue = issue_at(&path, number, |url| get(reach, dir, url))?;
    let (method, endpoint, payload, message) = match action {
        ForgeAction::Rename { title } if !title.trim().is_empty() => ("PATCH", path, Some(json!({"title":title})), "Renamed."),
        ForgeAction::SetBody { body } => ("PATCH", path, Some(json!({"body":body})), "Saved the description."),
        ForgeAction::Comment { body } if !body.trim().is_empty() => ("POST", format!("{path}/comments"), Some(json!({"body":body})), "Commented."),
        ForgeAction::Close { reason } if reason.is_empty() && issue["state"] == "open" => {
            let revision = issue["updated_at"].as_str().unwrap_or_default();
            if let Some(question) = ask(confirm, &["close", &dir.to_string_lossy(), &reach.repo, &path, revision], format!("Close #{number}?"), "You can reopen the issue later.") {
                return Ok(question);
            }
            ("PATCH", path, Some(json!({"state":"closed"})), "Closed the issue.")
        }
        ForgeAction::Reopen if issue["state"] == "closed" => ("PATCH", path, Some(json!({"state":"open"})), "Reopened the issue."),
        ForgeAction::AddLabel { name } => {
            let labels = pages(&format!("{root}/labels"), &mut |url| get(reach, dir, url))?;
            let id = label_id(&labels, &name)?;
            ("POST", format!("{path}/labels"), Some(json!({"labels":[id]})), "Added the label.")
        }
        ForgeAction::RemoveLabel { name } => {
            let id = label_id(issue["labels"].as_array().map_or(&[], Vec::as_slice), &name)?;
            ("DELETE", format!("{path}/labels/{id}"), None, "Removed the label.")
        }
        ForgeAction::React { comment, content } => {
            let id = comment.parse::<u64>().map_err(|_| "Invalid comment.")?;
            let comments = pages(&format!("{path}/comments"), &mut |url| get(reach, dir, url))?;
            if !comments.iter().any(|entry| entry["id"] == id) {
                return Err("This comment is no longer on the issue.".into());
            }
            let reaction = if content.is_empty() { "+1" } else { &content };
            ("POST", format!("{root}/issues/comments/{id}/reactions"), Some(json!({"content":reaction})), "Reacted.")
        }
        _ => return Err("This action is unavailable for the current Forgejo issue.".into()),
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
    let sha = pull["head"]["sha"].as_str().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("Invalid Forgejo head revision.")?;
    let statuses = pages(&format!("{root}/statuses/{sha}?sort=recentupdate"), &mut get)?;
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
                _ => "PENDING",
            };
            checks.push(json!({"context":name,"state":state}));
        }
    }
    let comments = pages(&format!("{root}/issues/{number}/comments"), &mut get)?;
    let reviews = pages(&format!("{path}/reviews"), &mut get)?;

    result["comments"] = comments.iter().map(note).collect();
    result["reviews"] = reviews.iter().filter(|review| review["state"] != "PENDING").map(note).collect();
    result["statusCheckRollup"] = Value::Array(checks);
    result["mergeable"] = if pull["mergeable"] == false { "CONFLICTING" } else { "UNKNOWN" }.into();
    Ok(result)
}

fn note(entry: &Value) -> Value {
    json!({"author":{"login":entry["user"]["login"]},"body":entry["body"],"createdAt":entry["created_at"],
           "submittedAt":entry["submitted_at"],"state":entry["state"],"id":entry["id"].as_u64().map(|id| id.to_string())})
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
    Ok(json!({"state":state,"number":number,"url":format!("https://{host}/{slug}/{}/{number}",noun(kind)),
        "headRefOid":item["head"]["sha"],"headRefName":item["head"]["ref"],"baseRefName":item["base"]["ref"],
        "title":item["title"],"body":item["body"],"author":item["user"],"labels":item["labels"],"assignees":item["assignees"],
        "createdAt":item["created_at"],"updatedAt":item["updated_at"],"closedAt":item["closed_at"],"mergedAt":item["merged_at"],
        "isDraft":item["draft"]==true}))
}

pub(super) fn item(reach: &Reach, dir: &Path, kind: ForgeKind, number: u64) -> Result<Value, String> {
    if kind == ForgeKind::PullRequests {
        return read(&reach.repo, number, |path| get(reach, dir, path));
    }
    let (host, slug) = repository(&reach.repo)?;
    let path = format!("repos/{slug}/issues/{number}");
    let issue = issue_at(&path, number, |url| get(reach, dir, url))?;
    let mut result = summary(host, slug, number, kind, &issue)?;
    result["comments"] = pages(&format!("{path}/comments"), &mut |url| get(reach, dir, url))?.iter().map(note).collect();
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
