//! What the page shows of an issue or a pull request that the tools' own lists and views leave out: how many comments
//! an issue has, what happened on it, the pull requests linked to it, and the diff of one commit.

use std::collections::HashMap;
use std::path::Path;

use ade_core::forge;
use serde_json::{Value, json};

use super::host::Provider;
use super::run::{Cli, Program, READ};
use super::{Reach, bitbucket, bitbucket_data_center, forgejo};

/// Adds how many comments each GitHub issue of a list has: `gh issue list` gives that only with their whole text.
pub(super) fn count_comments(reach: &Reach, dir: &Path, issues: &mut [Value]) {
    let ids: Vec<&str> = issues.iter().filter_map(|issue| issue["id"].as_str()).filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-=".contains(&byte))).collect();
    if ids.is_empty() {
        return;
    }
    // A hundred ids is the most one field takes.
    let fields: Vec<String> = ids.chunks(100).enumerate().map(|(at, ids)| format!("part{at}:nodes(ids:[\"{}\"]){{...on Issue{{id comments{{totalCount}}}}}}", ids.join("\",\""))).collect();
    let said = reach.cli.json(Program::Gh, dir, &["api", "graphql", "-f", &format!("query={{{}}}", fields.join(" "))]).unwrap_or_default();
    let counts: HashMap<String, Value> = said["data"]
        .as_object()
        .into_iter()
        .flatten()
        .flat_map(|(_, part)| part.as_array().into_iter().flatten())
        .filter_map(|node| Some((node["id"].as_str()?.to_string(), node["comments"]["totalCount"].clone())))
        .collect();
    for issue in issues {
        if let Some(count) = issue["id"].as_str().and_then(|id| counts.get(id)) {
            issue["commentCount"] = count.clone();
        }
    }
}

/// The diff of one commit of the repository.
pub(super) fn commit_diff(reach: &Reach, dir: &Path, oid: &str) -> Result<String, String> {
    if !(7..=64).contains(&oid.len()) || !oid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Choose a commit of this pull request.".into());
    }
    match reach.provider {
        Provider::Github => reach.cli.text(Program::Gh, dir, &["api", "-H", "Accept: application/vnd.github.diff", &format!("repos/{{owner}}/{{repo}}/commits/{oid}")], READ),
        Provider::Forgejo => forgejo::commit_diff(reach, dir, oid),
        Provider::Bitbucket => bitbucket::commit_diff(reach, oid),
        Provider::BitbucketDataCenter => bitbucket_data_center::commit_diff(reach, oid),
        other => Err(format!("Agent cannot read one commit of a {} on {}. Open it on the host.", other.review_term(), other.label())),
    }
}

/// What GitHub recorded on an issue besides its comments, and the pull requests that close or mention it, out of
/// `ISSUE_MORE`'s answer.
pub(super) fn add_history(issue: &mut Value, more: &Value) {
    let nodes = |list: &Value| list["nodes"].as_array().cloned().unwrap_or_default();
    let mut linked: Vec<Value> = nodes(&more["closedByPullRequestsReferences"]).iter().filter_map(|pull| mention(pull, true)).collect();
    let mut events = Vec::new();
    for entry in nodes(&more["timelineItems"]) {
        let (kind, detail) = match entry["__typename"].as_str().unwrap_or("") {
            "ClosedEvent" => ("closed", entry["stateReason"].clone()),
            "ReopenedEvent" => ("reopened", Value::Null),
            "LabeledEvent" => ("labeled", entry["label"]["name"].clone()),
            "UnlabeledEvent" => ("unlabeled", entry["label"]["name"].clone()),
            "AssignedEvent" => ("assigned", entry["assignee"]["login"].clone()),
            "UnassignedEvent" => ("unassigned", entry["assignee"]["login"].clone()),
            "RenamedTitleEvent" => ("renamed", entry["currentTitle"].clone()),
            "CrossReferencedEvent" => ("referenced", Value::Null),
            _ => continue,
        };
        let source = mention(&entry["source"], false).filter(|_| kind == "referenced");
        if let Some(pull) = source.as_ref().filter(|source| source["kind"] == "pr" && !linked.iter().any(|known| known["url"] == source["url"])) {
            linked.push(pull.clone());
        }
        events.push(json!({"id": entry["id"], "kind": kind, "detail": detail, "source": source, "actor": entry["actor"], "createdAt": entry["createdAt"]}));
    }
    (issue["events"], issue["linkedPullRequests"]) = (events.into(), linked.into());
}

/// An issue or pull request another one names; None when it has no page of its own to open.
fn mention(raw: &Value, closes: bool) -> Option<Value> {
    let repository = raw["repository"]["nameWithOwner"].as_str()?;
    let url = raw["url"].as_str().filter(|url| forge::is_web(url))?;
    let pull = closes || raw["__typename"] == "PullRequest";
    Some(json!({"kind": if pull { "pr" } else { "issue" }, "number": raw["number"].as_u64()?, "title": raw["title"], "state": raw["state"],
        "isDraft": raw["isDraft"] == true, "repository": repository, "url": url, "closes": closes}))
}

/// Every note of a GitLab merge request or issue, oldest first: the API gives a hundred at a time.
pub(super) fn gitlab_notes(cli: &Cli, dir: &Path, path: &str) -> Value {
    let mut notes = Vec::new();
    for page in 1..=10 {
        let Ok(Value::Array(rows)) = cli.json(Program::Glab, dir, &["api", &format!("{path}/notes?sort=asc&per_page=100&page={page}")]) else { break };
        let last = rows.len() < 100;
        notes.extend(rows);
        if last {
            break;
        }
    }
    notes.into()
}
